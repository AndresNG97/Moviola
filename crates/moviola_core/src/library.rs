//! The clips are the files in the folder: no database that could disagree with it.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};

use crate::{media::Codec, mp4::{Movie, TrackKind}};

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub path: PathBuf,
    pub title: String,
    /// Name of its folder.
    pub game: String,
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipInfo {
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: Option<Codec>,
}

impl ClipInfo {
    pub fn read(path: &Path) -> Result<Self> {
        let movie = Movie::open(path)?;
        let video = movie.video().context("El archivo no tiene vídeo")?;
        let TrackKind::Video { width, height } = video.format.kind else { unreachable!() };
        Ok(Self { seconds: movie.seconds(), width, height, fps: movie.fps(), codec: movie.codec() })
    }
}

/// Newest first.
pub fn list(root: &Path) -> Vec<Clip> {
    let mut clips = Vec::new();
    collect(root, "", &mut clips);
    for folder in fs::read_dir(root).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
        collect(&folder.path(), &folder.file_name().to_string_lossy(), &mut clips);
    }
    clips.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.title.cmp(&a.title)));
    clips
}

fn collect(folder: &Path, game: &str, clips: &mut Vec<Clip>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("mp4")) {
            continue;
        }
        let Ok(data) = entry.metadata() else { continue };
        clips.push(Clip {
            title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            game: game.into(),
            size: data.len(),
            modified: data.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            path,
        });
    }
}

/// Makes any text usable as a file name.
pub fn file_safe(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = clean.chars().take(80).collect();
    let short = short.trim_matches([' ', '.']).to_owned();
    const RESERVED: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "COM1", "LPT1"];
    match short.is_empty() || RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&short)) {
        true => "Clip".into(),
        false => short,
    }
}

/// Extension of files that are still being written.
pub const DRAFT: &str = "part";

/// `folder/title.mp4`, or with a number when that name is taken or about to be.
pub fn free_path(folder: &Path, title: &str) -> PathBuf {
    let title = file_safe(title);
    let candidate = |n: u32| folder.join(if n == 1 { format!("{title}.mp4") } else { format!("{title} ({n}).mp4") });
    (1..).map(candidate).find(|p| !p.exists() && !p.with_extension(DRAFT).exists()).unwrap()
}

pub fn rename(clip: &Path, title: &str) -> Result<PathBuf> {
    ensure!(!title.trim().is_empty(), "El nombre no puede quedar vacío");
    let folder = clip.parent().context("El clip no tiene carpeta")?;
    if clip.file_stem().is_some_and(|s| s.to_string_lossy() == file_safe(title)) {
        return Ok(clip.into());
    }
    let target = free_path(folder, title);
    fs::rename(clip, &target).context("No se pudo cambiar el nombre")?;
    Ok(target)
}

/// Pictures live apart, under the name of the clip and its game.
pub fn thumbnail(home: &Path, clip: &Path) -> PathBuf {
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let folder = part(clip.parent().and_then(Path::file_name));
    home.join("thumbnails").join(format!("{folder} - {}.jpg", part(clip.file_stem())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_windows_rejects_are_cleaned() {
        assert_eq!(file_safe("Honkai: Star  Rail."), "Honkai Star Rail");
        assert_eq!(file_safe("???"), "Clip");
        assert_eq!(file_safe("nul"), "Clip");
    }

    #[test]
    fn clips_are_listed_by_game_and_never_overwritten() {
        let root = std::env::temp_dir().join(format!("moviola-library-{}", std::process::id()));
        let folder = root.join("Portal");
        fs::create_dir_all(&folder).unwrap();
        fs::write(free_path(&folder, "Jump"), b"1").unwrap();
        fs::write(free_path(&folder, "Jump"), b"22").unwrap();
        fs::write(folder.join("notes.txt"), b"").unwrap();
        let clips = list(&root);
        assert_eq!(clips.len(), 2);
        assert!(clips.iter().all(|c| c.game == "Portal"));
        let renamed = rename(&folder.join("Jump (2).mp4"), "Best/jump").unwrap();
        assert_eq!(renamed, folder.join("Best jump.mp4"));
        fs::remove_dir_all(&root).unwrap();
    }
}
