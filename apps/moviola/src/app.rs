use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use egui::{Align2, Color32, Context, Frame, Margin, Panel, Rect, Sense, Ui, pos2, vec2};
use moviola_core::{
    library::{self, Clip},
    settings::{Settings, length_label},
    status::{State, Status},
};
use moviola_windows::{
    autostart,
    desktop::{self, Monitor},
    engine_link::{self, Command},
    paths,
    process::{ProcessMeter, Usage},
    system,
};

use crate::{
    chrome,
    jobs::{self, Job, Work},
    pages::{Page, capture::CapturePage, clips, editor::Editor, settings::SettingsPage},
    previews::Previews,
    text,
    theme::{self, icon},
    widgets::{self, Tone},
};

const MEASURE_EVERY: Duration = Duration::from_secs(1);
const RESCAN_EVERY: Duration = Duration::from_secs(5);
const NOTICE_TIME: Duration = Duration::from_secs(6);
const ENGINE_CARD_HEIGHT: f32 = 62.0;

pub struct App {
    pub shared: Shared,
    pub page: Page,
    pub editor: Option<Editor>,
    capture: CapturePage,
    settings: SettingsPage,
}

/// What every page can see and do.
pub struct Shared {
    pub context: Context,
    pub home: PathBuf,
    pub settings: Settings,
    saved_settings: Settings,
    pub status: Status,
    pub clips: Vec<Clip>,
    pub filter: Option<String>,
    pub monitors: Vec<Monitor>,
    pub previews: Previews,
    pub autostart: bool,
    /// Asked for by a page: open this clip.
    pub open: Option<Clip>,
    pub deleting: Option<Clip>,
    pub renaming: Option<(Clip, String)>,
    job: Option<Job>,
    engine: EngineView,
    scanned: Instant,
    notice: Option<Notice>,
}

#[derive(Default)]
struct EngineView {
    meter: Option<ProcessMeter>,
    usage: Usage,
    measured: Option<Instant>,
}

struct Notice {
    text: String,
    failed: bool,
    until: Instant,
}

impl App {
    pub fn new(context: &Context, page: Page) -> Self {
        theme::apply(context);
        jobs::forget_old_copies();
        let home = paths::home();
        let settings = Settings::load(&home);
        let mut shared = Shared {
            context: context.clone(),
            clips: library::list(&paths::clips(&settings)),
            saved_settings: settings.clone(),
            settings,
            status: Status::load(&home),
            filter: None,
            monitors: desktop::monitors(),
            previews: Previews::new(context, &home),
            autostart: autostart::is_enabled(),
            open: None,
            deleting: None,
            renaming: None,
            job: None,
            engine: EngineView::default(),
            scanned: Instant::now(),
            notice: None,
            home,
        };
        if engine_link::process_id().is_none() {
            shared.apply();
        }
        Self { shared, page, editor: None, capture: CapturePage::new(), settings: SettingsPage::new() }
    }
}

impl Shared {
    /// Saves the settings and makes the engine follow them, starting it if needed.
    fn apply(&mut self) {
        self.saved_settings = self.settings.clone();
        let engine = std::env::current_exe().map(|exe| exe.with_file_name(engine_link::ENGINE_EXE));
        let result = self.settings.save(&self.home).and_then(|()| Ok(engine?)).and_then(|engine| engine_link::apply(&engine));
        if let Err(error) = result {
            self.fail(&error);
        }
    }

    pub fn set_autostart(&mut self, on: bool) {
        let result = std::env::current_exe()
            .map_err(Into::into)
            .and_then(|exe| autostart::set(on.then(|| exe.with_file_name(engine_link::ENGINE_EXE)).as_deref()));
        if let Err(error) = result {
            self.fail(&error);
        }
        self.autostart = autostart::is_enabled();
    }

    /// Size of the game, or of the screen where it will probably be.
    pub fn native_size(&self) -> (u32, u32) {
        let screen = self.monitors.first().map_or((1920, 1080), |m| m.area.size());
        self.status.native.unwrap_or(screen)
    }

    pub fn work(&mut self, work: Work) {
        if self.job.is_none() {
            self.job = Some(Job::start(work, &self.context));
        }
    }

    pub fn is_working(&self) -> bool {
        self.job.is_some()
    }

    /// There is a dialog open.
    pub fn is_asking(&self) -> bool {
        self.deleting.is_some() || self.renaming.is_some()
    }

    pub fn say(&mut self, text: String) {
        self.notice = Some(Notice { text, failed: false, until: Instant::now() + NOTICE_TIME });
    }

    pub fn fail(&mut self, error: &anyhow::Error) {
        self.notice = Some(Notice { text: format!("{error:#}"), failed: true, until: Instant::now() + NOTICE_TIME * 2 });
    }

    #[cfg(test)]
    pub fn notice_text(&self) -> Option<&str> {
        self.notice.as_ref().map(|n| n.text.as_str())
    }

    pub fn rescan(&mut self) {
        self.scanned = Instant::now();
        self.clips = library::list(&paths::clips(&self.settings));
    }

    fn update(&mut self) {
        self.previews.collect();
        if self.engine.measured.is_none_or(|m| m.elapsed() >= MEASURE_EVERY) {
            self.measure();
        }
        if let Some(result) = self.job.as_ref().and_then(Job::finished) {
            self.job = None;
            match result {
                Ok(outcome) => {
                    self.say(outcome.message);
                    if outcome.created.is_some() {
                        self.rescan();
                    }
                }
                Err(error) => self.fail(&error),
            }
        }
        // While something is being dragged the value is not final yet.
        if self.settings != self.saved_settings && !self.context.input(|i| i.pointer.any_down()) {
            let folder = self.settings.folder != self.saved_settings.folder;
            self.apply();
            if folder {
                self.rescan();
            }
        }
        let pace = if self.job.is_some() { Duration::from_millis(60) } else { MEASURE_EVERY };
        self.context.request_repaint_after(pace);
    }

    fn measure(&mut self) {
        self.engine.measured = Some(Instant::now());
        let id = engine_link::process_id();
        if self.engine.meter.as_ref().map(|m| m.id) != id {
            self.engine.meter = id.and_then(ProcessMeter::new);
        }
        self.engine.usage = self.engine.meter.as_mut().map(ProcessMeter::sample).unwrap_or_default();
        let status = if id.is_some() { Status::load(&self.home) } else { Status { state: State::Failed, ..Status::default() } };
        let news = status.saved != self.status.saved;
        self.status = status;
        if news || self.scanned.elapsed() > RESCAN_EVERY {
            self.rescan();
        }
        // The tray menu can pause too.
        if self.settings == self.saved_settings {
            let paused = Settings::load(&self.home).paused;
            self.settings.paused = paused;
            self.saved_settings.paused = paused;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl App {
    pub fn draw(&mut self, ui: &mut Ui) {
        let context = ui.ctx().clone();
        self.shared.update();
        if let Some(clip) = self.shared.open.take() {
            self.editor = Some(Editor::open(clip, &self.shared));
        }
        if context.input(|i| i.viewport().close_requested()) {
            self.settings.stop_asking();
            if let Some(job) = &self.shared.job {
                job.cancel();
            }
        }

        let sidebar = Frame::new().fill(theme::SIDEBAR).inner_margin(Margin::same(14));
        Panel::left("sidebar").exact_size(212.0).resizable(false).show_separator_line(false).frame(sidebar).show(ui, |ui| self.sidebar(ui));

        let content = Frame::new().fill(theme::BACKGROUND).inner_margin(Margin { left: 28, right: 10, top: 40, bottom: 0 });
        egui::CentralPanel::default().frame(content).show(ui, |ui| {
            if let Some(editor) = &mut self.editor {
                if !editor.show(ui, &mut self.shared) {
                    self.editor = None;
                }
                return;
            }
            match self.page {
                Page::Clips => clips::show(ui, &mut self.shared),
                Page::Capture => self.capture.show(ui, &mut self.shared),
                Page::Settings => self.settings.show(ui, &mut self.shared),
            }
        });

        let window = context.content_rect();
        chrome::title_bar(ui, Rect::from_min_size(window.min, vec2(window.width(), chrome::TITLE_HEIGHT)));
        chrome::resize_edges(&context);
        self.job_bar(&context);
        self.notice(&context);
        self.confirm_delete(&context);
        self.ask_name(&context);
    }

    fn go(&mut self, page: Page) {
        self.editor = None;
        self.settings.stop_asking();
        match page {
            // They show what is installed, open or plugged in right now.
            Page::Capture if self.page != page => self.capture = CapturePage::new(),
            Page::Settings if self.page != page => self.settings = SettingsPage::new(),
            _ => {}
        }
        self.page = page;
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Moviola").font(theme::bold(20.0)));
        ui.add_space(18.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        for (page, glyph, label) in
            [(Page::Clips, icon::CLIPS, "Clips"), (Page::Capture, icon::CAPTURE, "Captura"), (Page::Settings, icon::SETTINGS, "Ajustes")]
        {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            let selected = self.page == page;
            if selected || response.hovered() {
                ui.painter().rect_filled(rect, 10.0, if selected { theme::SURFACE_HOVER } else { theme::SURFACE });
            }
            let ink = if selected { theme::TEXT } else { theme::WEAK };
            let glyph_ink = if selected { theme::ACCENT } else { theme::WEAK };
            ui.painter().text(pos2(rect.left() + 22.0, rect.center().y), Align2::CENTER_CENTER, glyph, theme::icons(16.0), glyph_ink);
            ui.painter().text(pos2(rect.left() + 42.0, rect.center().y), Align2::LEFT_CENTER, label, theme::text(14.0), ink);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.go(page);
            }
        }
        let free = ui.available_rect_before_wrap();
        let height = if self.shared.status.state == State::Capturing { ENGINE_CARD_HEIGHT + 46.0 } else { ENGINE_CARD_HEIGHT };
        let bottom = Rect::from_min_max(pos2(free.left(), free.bottom() - height), free.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
            if self.shared.status.state == State::Capturing {
                self.quick_actions(ui);
                ui.add_space(6.0);
            }
            self.engine_card(ui);
        });
    }

    fn quick_actions(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let main = self.shared.settings.clips[0];
            let hint = main.key.map_or(String::new(), |k| format!("En el juego: {}", k.label()));
            if widgets::button(ui, Some(icon::SAVE), &format!("Últimos {}", length_label(main.seconds)), Tone::Quiet).on_hover_text(hint).clicked() {
                engine_link::send(Command::Clip(main.seconds));
            }
            let recording = self.shared.status.recording_since.is_some();
            let (glyph, hint) = if recording { (icon::STOP, "Parar la grabación") } else { (icon::RECORD, "Grabar desde ahora") };
            if widgets::icon_button(ui, glyph, hint).clicked() {
                engine_link::send(Command::ToggleRecording);
            }
        });
    }

    fn engine_card(&mut self, ui: &mut Ui) {
        let shared = &mut self.shared;
        let status = &shared.status;
        let recording = status.recording_since.and_then(|since| {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
            Some(now.saturating_sub(since))
        });
        let (color, label) = match (status.state, recording) {
            (_, Some(seconds)) => (theme::RECORDING, format!("Grabando {}", text::duration(seconds as f64))),
            (State::Capturing, _) => (theme::GOOD, status.target.clone().unwrap_or_default()),
            (State::Waiting, _) => (theme::WEAK, "Esperando".into()),
            (State::Paused, _) => (theme::WARNING, "En pausa".into()),
            (State::Failed, _) => (theme::DANGER, "Hay un problema".into()),
        };
        let hint = match (&status.problem, status.state) {
            (Some(problem), _) => problem.clone(),
            (None, State::Capturing) => "Lista para guardar lo que acaba de pasar".into(),
            (None, State::Waiting) => "Sin un juego abierto no graba ni gasta nada".into(),
            (None, State::Paused) => "No capturará nada hasta que la reanudes".into(),
            (None, State::Failed) => "El motor está apagado".into(),
        };
        let usage = shared.engine.usage;
        let running = shared.engine.meter.is_some();
        let mut toggle = false;
        let card = Frame::new().fill(theme::SURFACE).corner_radius(12).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ENGINE_CARD_HEIGHT - 24.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(120.0);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.0, color);
                        ui.add(egui::Label::new(egui::RichText::new(label).font(theme::bold(13.0))).truncate());
                    });
                    let detail = match running {
                        true => format!("{:.1} % CPU · {:.0} MB", usage.cpu, usage.memory_mb).replace('.', ","),
                        false => "Motor apagado".into(),
                    };
                    ui.label(egui::RichText::new(detail).font(theme::text(12.0)).color(theme::WEAK));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resume = shared.settings.paused || !running;
                    let (glyph, hint) = if resume { (icon::PLAY, "Reanudar") } else { (icon::PAUSE, "Pausar") };
                    toggle = widgets::icon_button(ui, glyph, hint).clicked();
                });
            });
        });
        card.response.on_hover_text(hint);
        if toggle {
            shared.settings.paused = running && !shared.settings.paused;
            shared.apply();
        }
    }

    fn job_bar(&mut self, context: &Context) {
        let Some(job) = &self.shared.job else { return };
        floating(context, "job", -20.0, |ui| {
            ui.set_width(360.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(310.0);
                    ui.label(egui::RichText::new(format!("{}…", job.label)).font(theme::bold(13.5)));
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
                    ui.painter().rect_filled(bar, 2.5, theme::OUTLINE);
                    let done = Rect::from_min_size(bar.min, vec2(bar.width() * job.progress(), bar.height()));
                    ui.painter().rect_filled(done, 2.5, theme::ACCENT);
                });
                if widgets::icon_button(ui, icon::CLOSE, "Cancelar").clicked() {
                    job.cancel();
                }
            });
        });
    }

    fn notice(&mut self, context: &Context) {
        let Some(notice) = self.shared.notice.take_if(|n| n.until > Instant::now()) else {
            self.shared.notice = None;
            return;
        };
        let mut closed = false;
        let height = if self.shared.job.is_some() { -96.0 } else { -20.0 };
        floating(context, "notice", height, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                let (glyph, ink) = if notice.failed { (icon::WARNING, theme::DANGER) } else { (icon::CHECK, theme::GOOD) };
                ui.label(egui::RichText::new(glyph).font(theme::icons(15.0)).color(ink));
                ui.scope(|ui| {
                    ui.set_max_width(520.0);
                    ui.add(egui::Label::new(&notice.text).wrap());
                });
                closed = widgets::icon_button(ui, icon::CLOSE, "Cerrar").clicked();
            });
        });
        if !closed {
            self.shared.notice = Some(notice);
        }
    }

    fn confirm_delete(&mut self, context: &Context) {
        let Some(clip) = self.shared.deleting.clone() else { return };
        let mut decision = None;
        let modal = egui::Modal::new(egui::Id::unique("delete")).frame(dialog_frame()).show(context, |ui| {
            ui.set_width(360.0);
            ui.label(egui::RichText::new(format!("¿Borrar «{}»?", text::title(&clip))).font(theme::bold(17.0)));
            ui.label(egui::RichText::new("Irá a la papelera de reciclaje.").color(theme::WEAK));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, None, "Borrar", Tone::Danger).clicked() {
                    decision = Some(true);
                }
                if widgets::button(ui, None, "Cancelar", Tone::Quiet).clicked() {
                    decision = Some(false);
                }
            });
        });
        if decision.is_some() || modal.should_close() {
            self.shared.deleting = None;
        }
        if decision == Some(true) {
            self.delete(&clip);
        }
    }

    pub fn delete(&mut self, clip: &Clip) {
        // The player holds the file.
        self.editor.take_if(|e| e.clip.path == clip.path);
        match system::recycle(&clip.path) {
            Ok(()) => _ = std::fs::remove_file(library::thumbnail(&self.shared.home, &clip.path)),
            Err(error) => self.shared.fail(&error),
        }
        self.shared.rescan();
    }

    fn ask_name(&mut self, context: &Context) {
        let Some((clip, mut name)) = self.shared.renaming.take() else { return };
        let mut decision = None;
        let modal = egui::Modal::new(egui::Id::unique("rename")).frame(dialog_frame()).show(context, |ui| {
            ui.set_width(380.0);
            ui.label(egui::RichText::new("Nombre del clip").font(theme::bold(17.0)));
            ui.add_space(4.0);
            let edit = egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9));
            let response = ui.add(edit);
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                decision = Some(true);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, None, "Guardar", Tone::Primary).clicked() {
                    decision = Some(true);
                }
                if widgets::button(ui, None, "Cancelar", Tone::Quiet).clicked() {
                    decision = Some(false);
                }
            });
        });
        match decision {
            Some(true) => self.rename(&clip, &name),
            None if !modal.should_close() => self.shared.renaming = Some((clip, name)),
            _ => {}
        }
    }

    pub fn rename(&mut self, clip: &Clip, name: &str) {
        let editing = self.editor.take_if(|e| e.clip.path == clip.path).is_some();
        match library::rename(&clip.path, name) {
            Ok(path) => {
                let home = &self.shared.home;
                let _ = std::fs::rename(library::thumbnail(home, &clip.path), library::thumbnail(home, &path));
                self.shared.rescan();
                if editing {
                    self.shared.open = self.shared.clips.iter().find(|c| c.path == path).cloned();
                }
            }
            Err(error) => self.shared.fail(&error),
        }
    }
}

pub fn dialog_frame() -> Frame {
    Frame::new().fill(theme::SURFACE).corner_radius(16).inner_margin(22).stroke(egui::Stroke::new(1.0, theme::OUTLINE))
}

fn floating(context: &Context, id: &str, offset: f32, content: impl FnOnce(&mut Ui)) {
    egui::Area::new(egui::Id::unique(id)).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(106.0, offset)).show(context, |ui| {
        Frame::new()
            .fill(theme::SURFACE_HOVER)
            .corner_radius(14)
            .inner_margin(Margin::symmetric(16, 12))
            .stroke(egui::Stroke::new(1.0, theme::OUTLINE))
            .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(120) })
            .show(ui, content);
    });
}
