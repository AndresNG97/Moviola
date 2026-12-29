//! Decides what to capture and carries out what the user asks for.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result};
use moviola_core::{
    games::{self, Game, KnownPrograms},
    library,
    settings::{Capture, Settings, Sound, length_label},
    status::{State, Status},
};
use moviola_windows::{
    capture::{Source, hwnd},
    desktop::{self, AppWindow},
    engine_link::Command,
    evidence::Computer,
    paths, process,
    session::{Session, SessionSettings},
    sound::Origin,
};

use crate::{
    host::{Event, Face, Host, Waker},
    keys::{Action, Keys},
    log,
    notice::{self, Notice, Tone},
};

/// While something is being captured.
const WATCH_EVERY: Duration = Duration::from_secs(1);
/// Programs often show their window a moment after coming to the front.
const SECOND_LOOK: Duration = Duration::from_millis(1500);
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// Without pictures for this long, the game is drawing where windows cannot be seen.
const BLIND_AFTER: Duration = Duration::from_secs(4);
/// A new size has to last this long to be taken seriously.
const SETTLED_AFTER: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
struct Target {
    name: String,
    source: Source,
    native: (u32, u32),
    window: Option<isize>,
    process: Option<u32>,
}

struct Active {
    session: Session,
    target: Target,
    recording: bool,
    pictures: u64,
    last_picture: Instant,
    new_size: Option<((u32, u32), Instant)>,
}

pub struct Director<'a> {
    host: &'a Host,
    home: PathBuf,
    settings: Settings,
    status: Status,
    known: KnownPrograms,
    /// What has already been found out about each program.
    verdicts: HashMap<PathBuf, Option<String>>,
    active: Option<Active>,
    keys: Keys,
    /// The window is asking the user to press a key.
    keys_held: bool,
    notice: Notice,
    look_again: Option<Instant>,
    /// Last status given to the window.
    written: Option<Status>,
    saved: (mpsc::Sender<Saved>, mpsc::Receiver<Saved>),
}

struct Saved {
    result: Result<PathBuf>,
    title: String,
    detail: String,
}

impl<'a> Director<'a> {
    pub fn new(host: &'a Host) -> Self {
        let home = paths::home();
        let previous = Status::load(&home);
        let mut director = Self {
            host,
            settings: Settings::load(&home),
            status: Status { saved: previous.saved, last_saved: previous.last_saved, recent: previous.recent, ..Status::default() },
            home,
            known: KnownPrograms::bundled(),
            verdicts: HashMap::new(),
            active: None,
            keys: Keys::new(host.window),
            keys_held: false,
            notice: Notice::new(),
            look_again: None,
            written: None,
            saved: mpsc::channel(),
        };
        director.search();
        director.publish();
        director
    }

    pub fn next_check(&mut self) -> Option<Duration> {
        let now = Instant::now();
        let look = self.look_again.map(|t| t.saturating_duration_since(now));
        let watch = self.active.is_some().then_some(WATCH_EVERY);
        [look, watch, self.notice.left()].into_iter().flatten().min()
    }

    pub fn step(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Command(Command::Reload) => self.reload(),
                Event::Command(Command::Clip(seconds)) => self.save_clip(seconds),
                Event::Command(Command::ToggleRecording) => self.toggle_recording(),
                Event::Command(Command::HoldKeys(on)) => self.keys_held = on,
                Event::Key(id) => match self.keys.action(id) {
                    Some(Action::Clip(seconds)) => self.save_clip(seconds),
                    Some(Action::ToggleRecording) => self.toggle_recording(),
                    None => {}
                },
                Event::TogglePause => {
                    self.settings.paused = !self.settings.paused;
                    if let Err(error) = self.settings.save(&self.home) {
                        log(&error);
                    }
                    self.reload();
                }
                Event::Foreground => {
                    self.notice_foreground();
                    self.look_again = Some(Instant::now() + SECOND_LOOK);
                }
                Event::Display => {
                    if matches!(self.settings.capture, Capture::Screen { .. }) {
                        self.stop();
                    }
                    self.look_again = Some(Instant::now() + SECOND_LOOK);
                }
                Event::Command(Command::Quit) | Event::Quit => {}
            }
        }
        while let Ok(saved) = self.saved.1.try_recv() {
            self.announce(saved);
        }
        if self.active.is_some() {
            self.watch();
        }
        if self.look_again.is_some_and(|t| t <= Instant::now()) {
            self.look_again = None;
            self.notice_foreground();
        }
        self.publish();
    }

    /// Something came to the front: maybe a game.
    fn notice_foreground(&mut self) {
        if self.settings.paused {
            return;
        }
        if self.settings.capture != Capture::Games {
            if self.active.is_none() {
                self.search();
            }
            return;
        }
        let Some(front) = desktop::foreground().and_then(desktop::describe) else { return };
        let Some(name) = self.game_name(&front) else { return self.remember(front) };
        let same = self.active.as_ref().is_some_and(|a| a.target.process == Some(front.process));
        let recording = self.active.as_ref().is_some_and(|a| a.recording);
        if !same && !recording {
            self.start(window_target(&front, name));
        }
    }

    /// Looks for something to capture among everything that is open.
    fn search(&mut self) {
        if self.settings.paused || self.active.is_some() {
            return;
        }
        let target = match self.settings.capture.clone() {
            Capture::Games => desktop::windows().into_iter().find_map(|w| self.game_name(&w).and_then(|name| window_target(&w, name))),
            Capture::App { exe } => desktop::windows()
                .into_iter()
                .find(|w| games::same_path(&w.exe, &exe) && desktop::client_area(w.handle()).is_some())
                .and_then(|w| desktop::main_window(w.process))
                .and_then(|w| window_target(&w, games::display_name(&exe, &Computer::default()))),
            Capture::Screen { monitor } => {
                let monitors = desktop::monitors();
                let chosen = monitors.iter().find(|m| Some(&m.key) == monitor.as_ref()).or(monitors.first());
                chosen.map(|m| Target {
                    name: "Pantalla".into(),
                    source: Source::Monitor(m.handle),
                    native: m.area.size(),
                    window: None,
                    process: None,
                })
            }
        };
        self.start(target);
    }

    fn game_name(&mut self, window: &AppWindow) -> Option<String> {
        if !self.verdicts.contains_key(&window.exe) {
            let verdict = games::recognise(&window.exe, &self.settings.games, &self.known, &Computer::scan());
            self.verdicts.insert(window.exe.clone(), verdict);
        }
        self.verdicts[&window.exe].clone()
    }

    /// Unknown programs are offered in the window, in case one of them is a game.
    fn remember(&mut self, app: AppWindow) {
        let name = app.exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let windows = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_default();
        let ordinary = !app.exe.starts_with(&windows) && !self.known.others.iter().any(|o| o.eq_ignore_ascii_case(&name));
        if ordinary && !app.title.is_empty() {
            let title = games::display_name(&app.exe, &Computer::default());
            self.status.remember(Game { name: title, exe: app.exe });
        }
    }

    fn start(&mut self, target: Option<Target>) {
        let Some(target) = target else { return };
        self.stop();
        let audio = &self.settings.audio;
        let mut sounds = Vec::new();
        match (audio.sound, target.process) {
            (Sound::Nothing, _) => {}
            (Sound::Captured, Some(process)) => sounds.push((Origin::Program(process), audio.volume)),
            _ => sounds.push((Origin::Computer, audio.volume)),
        }
        if audio.microphone {
            sounds.push((Origin::Microphone(audio.microphone_device.clone()), audio.microphone_volume));
        }
        let settings = SessionSettings {
            source: target.source,
            native: target.native,
            quality: self.settings.quality,
            cursor: self.settings.show_cursor,
            sounds,
            seconds: self.settings.buffer_seconds(),
            memory_mb: self.settings.memory_mb,
            buffer_folder: paths::buffer(),
        };
        match Session::start(settings).with_context(|| format!("No se puede capturar {}", target.name)) {
            Ok(session) => {
                self.status.problem = None;
                self.status.native = Some(target.native);
                self.status.encoder = Some(session.encoder_name.clone());
                let now = Instant::now();
                self.active = Some(Active { session, target, recording: false, pictures: 0, last_picture: now, new_size: None });
            }
            Err(error) => {
                self.fail(&error);
                self.look_again = Some(Instant::now() + RETRY_AFTER);
            }
        }
    }

    fn stop(&mut self) {
        if self.active.as_ref().is_some_and(|a| a.recording) {
            self.toggle_recording();
        }
        if let Some(active) = self.active.take() {
            drop(active);
            process::release_memory();
        }
    }

    fn fail(&mut self, error: &anyhow::Error) {
        log(error);
        self.status.problem = Some(format!("{error:#}"));
    }

    /// Once per second while capturing.
    fn watch(&mut self) {
        let Some(active) = &mut self.active else { return };
        if let Some(error) = active.session.problem() {
            self.fail(&error);
            self.stop();
            self.look_again = Some(Instant::now() + SECOND_LOOK);
            return;
        }
        let Some(window) = active.target.window.map(hwnd) else { return };
        if !desktop::exists(window) || desktop::process_of(window) != active.target.process {
            // Many games replace their window with another one while they start.
            let next = active.target.process.and_then(desktop::main_window);
            let name = active.target.name.clone();
            match next.and_then(|w| window_target(&w, name)) {
                Some(target) => self.start(Some(target)),
                None => {
                    self.stop();
                    self.search();
                }
            }
            return;
        }

        let pictures = active.session.pictures();
        let in_front = desktop::foreground() == Some(window);
        if pictures != active.pictures || !in_front {
            active.pictures = pictures;
            active.last_picture = Instant::now();
        }
        let monitor = desktop::monitor_of(window);
        let area = desktop::client_area(window);
        if active.last_picture.elapsed() > BLIND_AFTER
            && matches!(active.target.source, Source::Window(_))
            && let Some(monitor) = &monitor
            && area.is_some_and(|a| a.size() == monitor.area.size())
        {
            let source = Source::MonitorBehind { monitor: monitor.handle, window: window.0 as isize };
            let target = Target { source, native: monitor.area.size(), ..active.target.clone() };
            return self.start(Some(target));
        }

        // The splash window is not the size of the game.
        let size = area.map(|a| a.size()).filter(|s| *s != active.target.native && !desktop::is_minimized(window));
        active.new_size = match (size, active.new_size) {
            (Some(size), Some((old, since))) if size == old => Some((old, since)),
            (Some(size), _) => Some((size, Instant::now())),
            (None, _) => None,
        };
        if let Some((size, since)) = active.new_size
            && since.elapsed() > SETTLED_AFTER
            && !active.recording
        {
            let target = Target { native: size, source: Source::Window(window.0 as isize), ..active.target.clone() };
            self.start(Some(target));
        }
    }

    fn reload(&mut self) {
        let old = std::mem::replace(&mut self.settings, Settings::load(&self.home));
        let new = &self.settings;
        self.status.problem = None;
        self.verdicts.clear();
        let same_capture = (&old.capture, &old.quality, &old.audio, &old.games, old.show_cursor, old.memory_mb, old.paused)
            == (&new.capture, &new.quality, &new.audio, &new.games, new.show_cursor, new.memory_mb, new.paused);
        if same_capture && let Some(active) = &mut self.active {
            active.session.set_length(self.settings.buffer_seconds());
            return;
        }
        self.stop();
        self.search();
    }

    fn path_for(&self, game: &str, kind: &str) -> (PathBuf, PathBuf) {
        let folder = paths::clips(&self.settings).join(library::file_safe(game));
        let path = library::free_path(&folder, &format!("{game} {}{kind}", moviola_windows::clock::stamp()));
        let thumbnail = library::thumbnail(&self.home, &path);
        (path, thumbnail)
    }

    fn save_clip(&mut self, seconds: u32) {
        let ready = self.active.as_ref().filter(|a| a.session.available_seconds() >= 1.0);
        let Some(active) = ready else {
            return self.tell("No hay nada que guardar", "Moviola no está capturando ningún juego", Tone::Bad);
        };
        let (path, thumbnail) = self.path_for(&active.target.name, "");
        let real = (active.session.available_seconds().round() as u32).min(seconds);
        let detail = format!("{} · {}", active.target.name, length_label(real));
        let report = self.reporter("Clip guardado".into(), detail);
        active.session.save_clip(seconds, path, thumbnail, report);
        // The sound says that the key worked; the card, that the file is there.
        if self.settings.play_sound {
            notice::play(Tone::Good);
        }
    }

    fn toggle_recording(&mut self) {
        let Some(active) = &self.active else {
            return self.tell("No hay nada que grabar", "Moviola no está capturando ningún juego", Tone::Bad);
        };
        let name = active.target.name.clone();
        if active.recording {
            let result = active.session.stop_recording();
            self.active.as_mut().unwrap().recording = false;
            self.status.recording_since = None;
            if self.settings.play_sound && result.is_ok() {
                notice::play(Tone::Good);
            }
            return self.announce(Saved { result, title: "Grabación guardada".into(), detail: name });
        }
        let (path, thumbnail) = self.path_for(&name, " grabación");
        match active.session.start_recording(path, thumbnail) {
            Ok(()) => {
                self.active.as_mut().unwrap().recording = true;
                self.status.recording_since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_secs());
                self.tell("Grabando", &name, Tone::Good);
            }
            Err(error) => self.tell("No se puede grabar", &format!("{error:#}"), Tone::Bad),
        }
    }

    fn reporter(&self, title: String, detail: String) -> impl FnOnce(Result<PathBuf>) + Send + 'static {
        let (sender, waker): (_, Waker) = (self.saved.0.clone(), self.host.waker());
        move |result| {
            let _ = sender.send(Saved { result, title, detail });
            waker.wake();
        }
    }

    fn announce(&mut self, saved: Saved) {
        match saved.result {
            Ok(path) => {
                self.status.last_saved = Some(path);
                self.status.saved = self.status.saved.wrapping_add(1);
                self.card(&saved.title, &saved.detail, Tone::Good);
            }
            Err(error) => {
                self.fail(&error);
                self.tell("No se pudo guardar", &format!("{error:#}"), Tone::Bad);
            }
        }
    }

    fn tell(&mut self, title: &str, detail: &str, tone: Tone) {
        if self.settings.play_sound {
            notice::play(tone);
        }
        self.card(title, detail, tone);
    }

    fn card(&mut self, title: &str, detail: &str, tone: Tone) {
        if self.settings.show_notice {
            let over = self.active.as_ref().and_then(|a| a.target.window).map(hwnd);
            self.notice.show(over, title, detail, tone);
        }
    }

    /// Brings the keys, the tray and the status file up to date.
    fn publish(&mut self) {
        let mut wanted = Vec::new();
        if self.active.is_some() && !self.keys_held {
            wanted.extend(self.settings.clips.iter().filter_map(|c| Some((c.key?, Action::Clip(c.seconds)))));
            wanted.extend(self.settings.record_key.map(|k| (k, Action::ToggleRecording)));
        }
        let taken = self.keys.set(wanted);
        if !taken.is_empty() {
            let names: Vec<String> = taken.iter().map(|k| k.label()).collect();
            self.fail(&anyhow::anyhow!("Otro programa ya usa {}: elige otra tecla en Ajustes", names.join(" y ")));
        }

        self.status.target = self.active.as_ref().map(|a| a.target.name.clone());
        self.status.state = match &self.active {
            _ if self.settings.paused => State::Paused,
            Some(_) => State::Capturing,
            None if self.status.problem.is_some() => State::Failed,
            None => State::Waiting,
        };
        let recording = self.active.as_ref().is_some_and(|a| a.recording);
        if self.active.is_none() {
            self.status.recording_since = None;
        }
        let tip = match (&self.status.target, recording) {
            _ if self.settings.paused => "Moviola · En pausa".into(),
            (Some(name), true) => format!("Moviola · Grabando {name}"),
            (Some(name), false) => format!("Moviola · Atento a {name}"),
            (None, _) => "Moviola · Esperando un juego".into(),
        };
        self.host.show(Face {
            tip,
            capturing: self.active.is_some(),
            recording,
            paused: self.settings.paused,
            clips: self.settings.clips.iter().map(|c| c.seconds).collect(),
        });
        // Nothing is written while nothing changes.
        if self.written.as_ref() != Some(&self.status) {
            match self.status.save(&self.home) {
                Ok(()) => self.written = Some(self.status.clone()),
                Err(error) => log(&error),
            }
        }
    }
}

impl Drop for Director<'_> {
    fn drop(&mut self) {
        self.stop();
        self.status = Status { recent: std::mem::take(&mut self.status.recent), saved: self.status.saved, last_saved: self.status.last_saved.take(), ..Status::default() };
        let _ = self.status.save(&self.home);
    }
}

fn window_target(window: &AppWindow, name: String) -> Option<Target> {
    let handle = window.handle();
    let native = desktop::client_area(handle)?.size();
    // Minimised or still being born.
    if desktop::is_minimized(handle) || native.0 < 160 || native.1 < 120 {
        return None;
    }
    Some(Target { name, source: Source::Window(window.window), native, window: Some(window.window), process: Some(window.process) })
}
