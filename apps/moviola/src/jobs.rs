//! Slow work on clips, one after another, without stopping the window.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime},
};

use anyhow::{Context as _, Result};
use egui::Context;
use moviola_core::{library::{self, ClipInfo}, shrink, trim};
use moviola_windows::{share, transcode};

#[derive(Clone, Debug)]
pub struct Selection {
    pub clip: PathBuf,
    pub from: f64,
    pub to: f64,
    /// Nothing is left out.
    pub whole: bool,
}

#[derive(Clone, Debug)]
pub enum Work {
    /// A new clip next to the original.
    Save(Selection),
    /// To the clipboard, as it is.
    Copy(Selection),
    /// To the clipboard, compressed to fit in this many MB.
    CopySmall(Selection, u32),
}

pub struct Job {
    pub label: String,
    progress: Arc<AtomicU32>,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Outcome>>,
}

pub struct Outcome {
    pub message: String,
    pub created: Option<PathBuf>,
}

impl Job {
    pub fn start(work: Work, context: &Context) -> Self {
        let (sender, result) = mpsc::channel();
        let (progress, cancelled) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let label = match &work {
            Work::Save(_) => "Guardando el recorte".into(),
            Work::Copy(_) => "Copiando".into(),
            Work::CopySmall(_, megabytes) => format!("Comprimiendo a {megabytes} MB"),
        };
        let (reported, stop, context) = (progress.clone(), cancelled.clone(), context.clone());
        thread::spawn(move || {
            let mut report = |value: f32| {
                reported.store((value * 1000.0) as u32, Relaxed);
                !stop.load(Relaxed)
            };
            let _ = sender.send(run(work, &mut report));
            context.request_repaint();
        });
        Self { label, progress, cancelled, result }
    }

    pub fn progress(&self) -> f32 {
        self.progress.load(Relaxed) as f32 / 1000.0
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    pub fn finished(&self) -> Option<Result<Outcome>> {
        self.result.try_recv().ok()
    }
}

fn run(work: Work, progress: &mut dyn FnMut(f32) -> bool) -> Result<Outcome> {
    match work {
        Work::Save(selection) => {
            let folder = selection.clip.parent().context("El clip no tiene carpeta")?;
            let title = selection.clip.file_stem().unwrap_or_default().to_string_lossy();
            let target = library::free_path(folder, &format!("{title} recorte"));
            cut(&selection, &target)?;
            Ok(Outcome { message: "Recorte guardado como un clip nuevo".into(), created: Some(target) })
        }
        Work::Copy(selection) if selection.whole => {
            share::copy_file(&selection.clip)?;
            Ok(Outcome { message: "Clip copiado: pégalo donde quieras con Ctrl + V".into(), created: None })
        }
        Work::Copy(selection) => {
            let target = shared_path(&selection.clip, "recorte")?;
            cut(&selection, &target)?;
            share::copy_file(&target)?;
            Ok(Outcome { message: "Recorte copiado: pégalo donde quieras con Ctrl + V".into(), created: None })
        }
        Work::CopySmall(selection, megabytes) => {
            let limit = megabytes as u64 * 1_000_000;
            if selection.whole && selection.clip.metadata()?.len() <= limit {
                share::copy_file(&selection.clip)?;
                return Ok(Outcome { message: format!("Ya ocupaba menos de {megabytes} MB: copiado tal cual"), created: None });
            }
            let info = ClipInfo::read(&selection.clip)?;
            let plan = shrink::plan((info.width, info.height), info.fps, selection.to - selection.from, megabytes);
            let target = shared_path(&selection.clip, &format!("{megabytes} MB"))?;
            transcode::shrink(&selection.clip, &target, selection.from, selection.to, plan, progress)?;
            let size = target.metadata()?.len();
            anyhow::ensure!(size <= limit, "Es demasiado largo para {megabytes} MB: recórtalo o elige un tamaño mayor");
            share::copy_file(&target)?;
            let size = crate::text::size(size);
            Ok(Outcome { message: format!("Copiado: {size}, {}p a {} FPS. Pégalo con Ctrl + V", plan.height, plan.fps), created: None })
        }
    }
}

fn cut(selection: &Selection, target: &Path) -> Result<()> {
    let draft = target.with_extension(library::DRAFT);
    let result = trim::trim(&selection.clip, &draft, selection.from, selection.to).and_then(|()| Ok(fs::rename(&draft, target)?));
    if result.is_err() {
        let _ = fs::remove_file(&draft);
    }
    result
}

fn shared_folder() -> PathBuf {
    std::env::temp_dir().join("Moviola compartidos")
}

/// Copies made only to be pasted. The clipboard points at them, so they have to stay for a while.
fn shared_path(clip: &Path, detail: &str) -> Result<PathBuf> {
    let folder = shared_folder();
    fs::create_dir_all(&folder)?;
    let title = clip.file_stem().unwrap_or_default().to_string_lossy();
    Ok(library::free_path(&folder, &format!("{title} {detail}")))
}

pub fn forget_old_copies() {
    const AGE: Duration = Duration::from_secs(2 * 24 * 3600);
    for entry in fs::read_dir(shared_folder()).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|a| a > AGE));
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}
