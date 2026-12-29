use std::{env, path::PathBuf};

use moviola_core::settings::Settings;
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Documents, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};

/// `MOVIOLA_HOME` points the whole app at another folder (tests, second library).
fn alternative() -> Option<PathBuf> {
    env::var_os("MOVIOLA_HOME").map(Into::into)
}

/// Settings, thumbnails and the log.
pub fn home() -> PathBuf {
    alternative().unwrap_or_else(|| known(&FOLDERID_Documents, "Documents").join("Moviola"))
}

/// Where the clips go.
pub fn clips(settings: &Settings) -> PathBuf {
    settings.folder.clone().or_else(|| alternative().map(|a| a.join("clips"))).unwrap_or_else(|| known(&FOLDERID_Videos, "Videos").join("Moviola"))
}

/// Video that is waiting to be saved or forgotten.
pub fn buffer() -> PathBuf {
    alternative().map_or_else(|| env::temp_dir().join("Moviola"), |a| a.join("buffer"))
}

fn known(id: &windows::core::GUID, fallback: &str) -> PathBuf {
    unsafe {
        if let Ok(path) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
            let text = path.to_string();
            CoTaskMemFree(Some(path.0.cast()));
            if let Ok(text) = text {
                return text.into();
            }
        }
    }
    PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join(fallback)
}
