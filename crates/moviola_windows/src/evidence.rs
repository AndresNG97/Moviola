//! Finds the games that stores have installed and asks Windows about the rest.

use std::{
    fs,
    path::{Path, PathBuf},
};

use moviola_core::games::{Evidence, Installed};
use windows::{
    Win32::{Foundation::ERROR_SUCCESS, Storage::FileSystem::*, System::Registry::*},
    core::{PCWSTR, w},
};

use crate::{system, wide};

#[derive(Default)]
pub struct Computer {
    installed: Vec<Installed>,
}

impl Computer {
    /// Looks at the disk again. Cheap enough to do it every time an unknown program appears.
    pub fn scan() -> Self {
        let mut installed = Vec::new();
        installed.extend(steam());
        installed.extend(epic());
        installed.extend(gog());
        installed.extend(folders());
        Self { installed }
    }
}

impl Evidence for Computer {
    fn installed(&self) -> &[Installed] {
        &self.installed
    }

    fn windows_says_game(&self, exe: &Path) -> bool {
        known_by_windows().iter().any(|path| moviola_core::games::same_path(path, exe))
    }

    fn product_name(&self, exe: &Path) -> Option<String> {
        ["ProductName", "FileDescription"].into_iter().find_map(|field| version_text(exe, field))
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Executables that Windows has seen behave like a game.
pub fn known_by_windows() -> Vec<PathBuf> {
    const STORE: PCWSTR = w!("System\\GameConfigStore\\Children");
    let path = |name: &String| text_value(HKEY_CURRENT_USER, &format!("System\\GameConfigStore\\Children\\{name}"), "MatchedExeFullPath");
    subkeys(HKEY_CURRENT_USER, STORE).iter().filter_map(path).map(PathBuf::from).collect()
}

fn steam() -> Vec<Installed> {
    let Some(root) = system::steam_folder() else { return Vec::new() };
    let libraries = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
    let mut folders: Vec<PathBuf> = values(&libraries, "path").map(|p| PathBuf::from(p.replace("\\\\", "\\"))).collect();
    if folders.is_empty() {
        folders.push(root);
    }
    let mut games = Vec::new();
    for apps in folders.iter().map(|f| f.join("steamapps")) {
        for entry in fs::read_dir(&apps).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let manifest = fs::read_to_string(entry.path()).unwrap_or_default();
            if let (Some(name), Some(folder)) = (values(&manifest, "name").next(), values(&manifest, "installdir").next()) {
                games.push(Installed { name, folder: apps.join("common").join(folder) });
            }
        }
    }
    games
}

/// Every `"key"  "value"` of Valve's text format.
fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let mut parts = line.trim().split('"').skip(1).step_by(2);
        parts.next().filter(|k| k.eq_ignore_ascii_case(key))?;
        parts.next().map(str::to_owned)
    })
}

fn epic() -> Vec<Installed> {
    let root = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_default();
    let folder = root.join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
    let read = |path: PathBuf| -> Option<Installed> {
        let manifest: serde_json::Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        Some(Installed { name: manifest["DisplayName"].as_str()?.into(), folder: manifest["InstallLocation"].as_str()?.into() })
    };
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| read(e.path())).collect()
}

fn gog() -> Vec<Installed> {
    const ROOT: &str = "SOFTWARE\\WOW6432Node\\GOG.com\\Games";
    let root = wide(ROOT);
    subkeys(HKEY_LOCAL_MACHINE, PCWSTR(root.as_ptr()))
        .iter()
        .filter_map(|id| {
            let value = |name| text_value(HKEY_LOCAL_MACHINE, &format!("{ROOT}\\{id}"), name);
            Some(Installed { name: value("gameName")?, folder: value("path")?.into() })
        })
        .collect()
}

/// Stores that only leave a folder per game.
fn folders() -> Vec<Installed> {
    let drives = ('C'..='Z').map(|d| PathBuf::from(format!("{d}:\\XboxGames"))).filter(|p| p.is_dir());
    drives
        .flat_map(|root| fs::read_dir(root).into_iter().flatten().flatten())
        .filter(|e| e.path().is_dir())
        .map(|e| Installed { name: e.file_name().to_string_lossy().into_owned(), folder: e.path() })
        .collect()
}

fn subkeys(root: HKEY, path: PCWSTR) -> Vec<String> {
    let mut key = HKEY::default();
    let mut names = Vec::new();
    unsafe {
        if RegOpenKeyExW(root, path, None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return names;
        }
        loop {
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            let result =
                RegEnumKeyExW(key, names.len() as u32, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None);
            if result != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..length as usize]));
        }
        let _ = RegCloseKey(key);
    }
    names
}

fn text_value(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (result == ERROR_SUCCESS).then(|| crate::desktop::text(&buffer)).filter(|t| !t.is_empty())
}

/// A text from the version information of an executable.
fn version_text(exe: &Path, field: &str) -> Option<String> {
    let path = wide(exe);
    let path = PCWSTR(path.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |name: &str| {
            let name = wide(name);
            let (mut found, mut length) = (std::ptr::null_mut(), 0);
            let ok = VerQueryValueW(data.as_ptr().cast(), PCWSTR(name.as_ptr()), &mut found, &mut length).as_bool();
            (ok && length > 0 && !found.is_null()).then_some((found.cast::<u16>(), length as usize))
        };
        let (translation, _) = query("\\VarFileInfo\\Translation")?;
        let (language, page) = (*translation, *translation.add(1));
        let (text, length) = query(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\{field}"))?;
        let text = crate::desktop::text(std::slice::from_raw_parts(text, length));
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valve_text_is_understood() {
        let text = "\"AppState\"\n{\n\t\"appid\"\t\t\"400\"\n\t\"name\"\t\t\"Portal\"\n\t\"installdir\"\t\t\"Portal\"\n}";
        assert_eq!(values(text, "name").collect::<Vec<_>>(), ["Portal"]);
    }
}
