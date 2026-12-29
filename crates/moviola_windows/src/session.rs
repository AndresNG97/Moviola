//! One capture from start to end: pictures and sound go in, a buffer that can become a clip comes out.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use moviola_core::{
    bitstream,
    library::DRAFT,
    media::{AUDIO_RATE, Packet, VIDEO_RATE},
    mixer::Mixer,
    mp4::TrackFormat,
    recording::{self, Recording},
    replay::{ReplayBuffer, Segment, Spiller},
    settings::{Audio, Quality},
};
use windows::Win32::{
    Foundation::WAIT_FAILED,
    Graphics::{
        Direct3D11::*,
        Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
    },
    System::{
        Com::{COINIT_MULTITHREADED, CoInitializeEx},
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, WaitForMultipleObjects},
    },
};

use crate::{
    aac::AacEncoder,
    capture::{Capture, Picture, Signal, Source},
    clock,
    desktop::Area,
    encoder::{Canvas, Encoder, EncoderSettings},
    gpu::Gpu,
    scaler::{Colors, Scaler},
    sound::{Listener, Origin},
};

#[derive(Clone, Debug)]
pub struct SessionSettings {
    pub source: Source,
    /// Size of what is being captured, before scaling.
    pub native: (u32, u32),
    pub quality: Quality,
    pub cursor: bool,
    /// What to listen to, and how loud each thing goes.
    pub sounds: Vec<(Origin, f32)>,
    pub seconds: u32,
    pub memory_mb: u32,
    pub buffer_folder: PathBuf,
}

/// Between pictures that come slowly, such as a blinking cursor, the last one is sent again this often.
/// When the encoder of an AMD card dozes off, its driver counts all that time as work as soon as it wakes
/// up: the task manager showed 45 % for two pictures per second, and shows 3 % with this.
const PULSE: i64 = clock::SECOND * 7 / 100;
/// Without changes for this long the graphics card is left alone. Not longer: keeping the encoder awake
/// takes real power (10 W on an idle Radeon RX 9070 XT).
const LIVELY: i64 = clock::SECOND * 2;
/// A still picture is compressed this many times, and what came out is repeated. Two, because the
/// identifiers of consecutive key pictures have to differ.
const STILL_PICTURES: u32 = 2;
/// How often the buffer gets a still picture.
const HEARTBEAT: i64 = clock::SECOND / 2;
const AUDIO_PACE: Duration = Duration::from_millis(20);
/// Sound older than this has surely arrived.
const AUDIO_DELAY: i64 = AUDIO_RATE as i64 / 10;
/// Time for the encoders to deliver what had happened when a clip was asked for.
const SETTLE: Duration = Duration::from_millis(250);
const MICROPHONE_RETRY: Duration = Duration::from_secs(3);
const THUMBNAIL_WIDTH: u32 = 640;

pub struct Session {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    pub encoder_name: String,
    pub settings: SessionSettings,
}

struct Shared {
    gpu: Gpu,
    /// Instant zero of the buffer.
    origin: i64,
    buffer: Mutex<ReplayBuffer>,
    video_format: OnceLock<TrackFormat>,
    with_sound: bool,
    last: Mutex<Option<Canvas>>,
    frame_size: (u32, u32),
    stopping: AtomicBool,
    wake: Signal,
    pictures: AtomicU64,
    skipped: AtomicU64,
    problem: Mutex<Option<anyhow::Error>>,
    keeper: Mutex<mpsc::Sender<Errand>>,
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

enum Errand {
    Completed(Arc<Segment>),
    StartRecording(PathBuf),
    StopRecording(mpsc::Sender<Result<PathBuf>>),
    End,
}

impl Shared {
    fn push(&self, packet: Packet) {
        let completed = self.buffer().push(packet);
        if let Some(segment) = completed {
            self.ask(Errand::Completed(segment));
        }
    }

    fn buffer(&self) -> MutexGuard<'_, ReplayBuffer> {
        self.buffer.lock().unwrap()
    }

    fn ask(&self, errand: Errand) {
        let _ = self.keeper.lock().unwrap().send(errand);
    }

    fn formats(&self) -> Result<Vec<TrackFormat>> {
        let mut formats = vec![self.video_format.get().context("Todavía no hay nada grabado")?.clone()];
        if self.with_sound {
            formats.push(TrackFormat::audio(bitstream::audio_entry(Audio::BITRATE)));
        }
        Ok(formats)
    }

    fn fail(&self, error: anyhow::Error) {
        self.problem.lock().unwrap().get_or_insert(error);
    }

    /// Ticks of video since the beginning.
    fn now(&self) -> i64 {
        (clock::now() - self.origin) * VIDEO_RATE as i64 / clock::SECOND
    }
}

impl Session {
    pub fn start(settings: SessionSettings) -> Result<Self> {
        let gpu = Gpu::new()?;
        let size = settings.quality.output_size(settings.native);
        let (keeper, errands) = mpsc::channel();
        let shared = Arc::new(Shared {
            gpu,
            origin: clock::now(),
            buffer: Mutex::new(ReplayBuffer::new(kept(settings.seconds), VIDEO_RATE as i64 / settings.quality.fps as i64)),
            video_format: OnceLock::new(),
            with_sound: !settings.sounds.is_empty(),
            last: Mutex::new(None),
            frame_size: size,
            stopping: AtomicBool::new(false),
            wake: Signal::new()?,
            pictures: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            problem: Mutex::new(None),
            keeper: Mutex::new(keeper),
        });

        let (ready, started) = mpsc::channel();
        let mut threads = Vec::new();
        let (video, options) = (shared.clone(), settings.clone());
        threads.push(thread::Builder::new().name("video".into()).spawn(move || {
            if let Err(error) = film(&video, &options, &ready) {
                // Whoever started the session is told directly; later problems wait to be asked for.
                if let Err(mpsc::SendError(Err(error))) = ready.send(Err(error)) {
                    video.fail(error);
                }
            }
        })?);
        let encoder_name = match started.recv().context("La captura no llegó a empezar").and_then(|r| r) {
            Ok(name) => name,
            Err(error) => {
                shared.stopping.store(true, Relaxed);
                threads.into_iter().for_each(|t| _ = t.join());
                return Err(error);
            }
        };
        drop(started);

        if shared.with_sound {
            let (audio, sounds) = (shared.clone(), settings.sounds.clone());
            threads.push(thread::Builder::new().name("sound".into()).spawn(move || {
                if let Err(error) = listen(&audio, &sounds) {
                    audio.fail(error);
                }
            })?);
        }
        let spiller = Spiller::new(settings.buffer_folder.clone(), settings.memory_mb as usize * 1_000_000);
        let keeper = shared.clone();
        threads.push(thread::Builder::new().name("keeper".into()).spawn(move || keep(&keeper, &errands, spiller))?);
        Ok(Self { shared, threads, encoder_name, settings })
    }

    /// Pictures received from the game so far.
    pub fn pictures(&self) -> u64 {
        self.shared.pictures.load(Relaxed)
    }

    /// Pictures given up because the graphics card could not keep up.
    pub fn skipped(&self) -> u64 {
        self.shared.skipped.load(Relaxed)
    }

    pub fn available_seconds(&self) -> f64 {
        self.shared.buffer().available() as f64 / VIDEO_RATE as f64
    }

    pub fn memory(&self) -> usize {
        self.shared.buffer().memory()
    }

    /// Why the capture broke, once.
    pub fn problem(&self) -> Option<anyhow::Error> {
        self.shared.problem.lock().unwrap().take()
    }

    pub fn set_length(&mut self, seconds: u32) {
        self.settings.seconds = seconds;
        self.shared.buffer().set_length(kept(seconds));
    }

    /// Saves what happened until this very moment. `done` is called from another thread.
    pub fn save_clip(&self, seconds: u32, path: PathBuf, thumbnail: PathBuf, done: impl FnOnce(Result<PathBuf>) + Send + 'static) {
        let shared = self.shared.clone();
        let until = shared.now();
        // Takes the name now, so that nothing else saved in the same second gets it too.
        let _ = path.parent().map(fs::create_dir_all);
        let _ = fs::File::create(path.with_extension(DRAFT));
        thread::spawn(move || {
            let _ = take_thumbnail(&shared, &thumbnail);
            thread::sleep(SETTLE);
            let segments = shared.buffer().last(seconds as i64 * VIDEO_RATE as i64, until);
            let result = shared.formats().and_then(|formats| write_clip(&path, &formats, &segments, until));
            drop(segments);
            done(result.map(|()| path));
        });
    }

    pub fn start_recording(&self, path: PathBuf, thumbnail: PathBuf) -> Result<()> {
        self.shared.formats()?;
        let shared = self.shared.clone();
        thread::spawn(move || _ = take_thumbnail(&shared, &thumbnail));
        self.shared.ask(Errand::StartRecording(path));
        Ok(())
    }

    pub fn stop_recording(&self) -> Result<PathBuf> {
        thread::sleep(SETTLE);
        let (answer, result) = mpsc::channel();
        self.shared.ask(Errand::StopRecording(answer));
        result.recv().context("La grabación se perdió")?
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Relaxed);
        self.shared.wake.set();
        self.shared.ask(Errand::End);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// A bit more than asked, so that a clip is never short.
fn kept(seconds: u32) -> i64 {
    (seconds as i64 + 1) * VIDEO_RATE as i64
}

/// Nobody sees a half-written file under its final name.
fn write_clip(path: &Path, formats: &[TrackFormat], segments: &[Arc<Segment>], until: i64) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("No se pudo crear {}", folder.display()))?;
    }
    let draft = path.with_extension(DRAFT);
    let result = recording::save_clip(&draft, formats, segments, until).and_then(|()| Ok(fs::rename(&draft, path)?));
    if result.is_err() {
        let _ = fs::remove_file(&draft);
    }
    result
}

fn film(shared: &Arc<Shared>, settings: &SessionSettings, ready: &mpsc::Sender<Result<String>>) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    let fps = settings.quality.fps;
    let (width, height) = shared.frame_size;
    let options = EncoderSettings {
        codec: settings.quality.codec,
        width,
        height,
        fps,
        bitrate: settings.quality.bitrate_mbps * 1_000_000,
        strict: false,
    };
    let sink = shared.clone();
    let output = move |packet: Packet, configuration: &Option<Vec<u8>>| {
        if sink.video_format.get().is_none()
            && let Some(configuration) = configuration
        {
            let entry = bitstream::video_entry(options.codec, width, height, configuration);
            let _ = sink.video_format.set(TrackFormat::video(width, height, entry));
        }
        sink.push(packet);
    };
    let mut encoder = Encoder::new(&shared.gpu, options, Box::new(output))?;
    let mut capture = Capture::start(&shared.gpu, settings.source, fps, settings.cursor)?;
    let mut scaler = Scaler::new(&shared.gpu, (settings.native, Colors::Rgb), (shared.frame_size, Colors::Video))?;
    let _ = ready.send(Ok(encoder.name.clone()));

    let slot_of = |time: i64| ((time - shared.origin) as f64 * fps as f64 / clock::SECOND as f64).round() as i64;
    let time_of = |slot: i64| slot * VIDEO_RATE as i64 / fps as i64;
    let mut last_slot = -1;
    let mut last_sent = clock::now();
    let mut last_change = last_sent;
    // Times that a still picture has been compressed.
    let mut still = 0;
    // Too soon after the last one, but it may be the one that stays on the screen.
    let mut late: Option<Picture> = None;
    let events = [capture.arrived(), shared.wake.handle()];
    while !shared.stopping.load(Relaxed) && !capture.is_closed() {
        let pace = if still == STILL_PICTURES && late.is_none() { HEARTBEAT } else { PULSE };
        let patience = ((pace - (clock::now() - last_sent)) / 10_000).clamp(1, 500) as u32;
        if unsafe { WaitForMultipleObjects(&events, false, patience) } == WAIT_FAILED {
            bail!("La captura se detuvo");
        }
        let (picture, slot) = match capture.take()? {
            Some(picture) => {
                shared.pictures.fetch_add(1, Relaxed);
                let slot = slot_of(picture.time);
                if slot <= last_slot {
                    late = Some(picture);
                    continue;
                }
                late = None;
                (Some(picture), slot)
            }
            None if clock::now() - last_sent >= pace => {
                last_sent = clock::now();
                (late.take(), slot_of(last_sent))
            }
            None => continue,
        };
        if slot <= last_slot {
            late = picture;
            continue;
        }
        if let Some(picture) = picture {
            let Some(canvas) = encoder.canvas()? else {
                shared.skipped.fetch_add(1, Relaxed);
                continue;
            };
            scaler.run((&picture.texture, 0), picture.crop, (&canvas.texture, canvas.slice))?;
            drop(picture);
            if encoder.submit(&canvas, slot, false)? {
                last_slot = slot;
                last_sent = clock::now();
                last_change = last_sent;
                still = 0;
                *shared.last.lock().unwrap() = Some(canvas);
            } else {
                shared.skipped.fetch_add(1, Relaxed);
            }
        } else if still == STILL_PICTURES {
            let repeated = shared.buffer().repeated(time_of(last_slot), time_of(slot));
            match repeated {
                Some(packet) => {
                    shared.push(packet);
                    last_slot = slot;
                }
                None => still = 0,
            }
        } else {
            let canvas = shared.last.lock().unwrap().clone();
            let quiet = last_sent - last_change >= LIVELY;
            if let Some(canvas) = canvas
                && encoder.submit(&canvas, slot, quiet)?
            {
                last_slot = slot;
                still += quiet as u32;
            }
        }
    }
    // The textures belong to the encoder's pool.
    shared.last.lock().unwrap().take();
    Ok(())
}

fn listen(shared: &Shared, sounds: &[(Origin, f32)]) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut encoder = AacEncoder::new(Audio::BITRATE)?;
    let gains: Vec<f32> = sounds.iter().map(|(_, gain)| *gain).collect();
    let mut mixer = Mixer::new(&gains, 0);
    // A microphone may be unplugged and come back; a clip without it is better than no clip.
    let mut ears: Vec<(Option<Listener>, Instant)> = sounds.iter().map(|(origin, _)| (Listener::open(origin).ok(), Instant::now())).collect();
    let frame_of = |time: i64| (time - shared.origin) * AUDIO_RATE as i64 / clock::SECOND;
    while !shared.stopping.load(Relaxed) {
        for (index, (listener, tried)) in ears.iter_mut().enumerate() {
            match listener {
                Some(open) => {
                    if open.read(|time, frames| mixer.push(index, frame_of(time), frames)).is_err() {
                        *listener = None;
                    }
                }
                None if tried.elapsed() > MICROPHONE_RETRY => {
                    *tried = Instant::now();
                    *listener = Listener::open(&sounds[index].0).ok();
                }
                None => {}
            }
        }
        while let Some((_, block)) = mixer.pull(frame_of(clock::now()) - AUDIO_DELAY) {
            encoder.encode(&block, |packet| shared.push(packet))?;
        }
        thread::sleep(AUDIO_PACE);
    }
    Ok(())
}

/// Long files and slow disks are dealt with here, away from the capture.
fn keep(shared: &Shared, errands: &mpsc::Receiver<Errand>, mut spiller: Spiller) {
    let mut recording: Option<Recording> = None;
    let mut broken: Option<anyhow::Error> = None;
    let close = |recording: Option<Recording>| match recording {
        Some(mut recording) => {
            if let Some(rest) = shared.buffer().unfinished() {
                recording.add(&rest)?;
            }
            recording.finish()
        }
        None => bail!("No se estaba grabando"),
    };
    while let Ok(errand) = errands.recv() {
        match errand {
            Errand::Completed(segment) => {
                if let Some(open) = &mut recording
                    && let Err(error) = open.add(&segment)
                {
                    broken = Some(error);
                    recording = None;
                }
                if let Err(error) = spiller.relieve(&shared.buffer) {
                    // Remembering less is better than filling the memory.
                    let shorter = shared.buffer().available() / 2;
                    shared.buffer().set_length(shorter);
                    eprintln!("{error:#}");
                }
            }
            Errand::StartRecording(path) => {
                let begin = || {
                    ensure!(recording.is_none(), "Ya se está grabando");
                    fs::create_dir_all(path.parent().context("Falta la carpeta")?)?;
                    Recording::create(&path, &shared.formats()?)
                };
                match begin() {
                    Ok(new) => recording = Some(new),
                    Err(error) => broken = Some(error),
                }
            }
            Errand::StopRecording(answer) => {
                let result = match broken.take() {
                    Some(error) => Err(error),
                    None => close(recording.take()),
                };
                let _ = answer.send(result);
            }
            Errand::End => break,
        }
    }
    if recording.is_some() {
        let _ = close(recording);
    }
}

fn take_thumbnail(shared: &Shared, path: &Path) -> Result<()> {
    let canvas = shared.last.lock().unwrap().clone().context("Todavía no hay ninguna imagen")?;
    let image = snapshot(&shared.gpu, (&canvas.texture, canvas.slice), Colors::Video, shared.frame_size, THUMBNAIL_WIDTH)?;
    save_thumbnail(&image, path)
}

pub fn save_thumbnail(image: &image::RgbImage, path: &Path) -> Result<()> {
    fs::create_dir_all(path.parent().context("Falta la carpeta")?)?;
    let mut bytes = Vec::new();
    image.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85))?;
    Ok(fs::write(path, bytes)?)
}

/// Brings a small copy of a texture to ordinary memory.
pub fn snapshot(gpu: &Gpu, texture: (&ID3D11Texture2D, u32), colors: Colors, size: (u32, u32), width: u32) -> Result<image::RgbImage> {
    let width = width.min(size.0) & !1;
    let height = (width * size.1 / size.0).max(2) & !1;
    let description = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    let small = gpu.texture(&description)?;
    let whole = Area { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
    Scaler::new(gpu, (size, colors), ((width, height), Colors::Rgb))?.run(texture, whole, (&small, 0))?;
    let readable = gpu.texture(&D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..description
    })?;
    let mut image = image::RgbImage::new(width, height);
    unsafe {
        gpu.context.CopyResource(&readable, &small);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.context.Map(&readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        for (y, row) in image.rows_mut().enumerate() {
            let line = std::slice::from_raw_parts((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), width as usize * 4);
            for (pixel, bgra) in row.zip(line.chunks_exact(4)) {
                *pixel = image::Rgb([bgra[2], bgra[1], bgra[0]]);
            }
        }
        gpu.context.Unmap(&readable, 0);
    }
    Ok(image)
}
