//! Decides whether a program is a game. The facts come from outside; here are only the rules.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What the user has said, which always wins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameRules {
    pub added: Vec<Game>,
    pub ignored: Vec<Game>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub exe: PathBuf,
}

/// A folder where a store keeps one game.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub name: String,
    pub folder: PathBuf,
}

/// Programs known beforehand, in `known_programs.json`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct KnownPrograms {
    /// Executable name -> game.
    pub games: std::collections::BTreeMap<String, String>,
    /// Never games, although stores install them like one or they fill the screen.
    pub others: Vec<String>,
    /// Files that game engines leave next to the executable.
    pub engine_files: Vec<String>,
    /// Endings of executables that only games have.
    pub engine_names: Vec<String>,
}

impl KnownPrograms {
    pub fn bundled() -> Self {
        serde_json::from_str(include_str!("known_programs.json")).expect("known_programs.json")
    }
}

/// What can be found out about an executable.
pub trait Evidence {
    fn installed(&self) -> &[Installed];
    /// Windows keeps its own list, the one behind the Game Bar.
    fn windows_says_game(&self, exe: &Path) -> bool;
    /// The name the program gives itself.
    fn product_name(&self, exe: &Path) -> Option<String>;
    fn exists(&self, path: &Path) -> bool;
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn is_inside(path: &Path, folder: &Path) -> bool {
    key(path).strip_prefix(&key(folder)).is_some_and(|rest| rest.starts_with('\\'))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The name of the game, or `None` when it is not one.
pub fn recognise(exe: &Path, rules: &GameRules, known: &KnownPrograms, evidence: &dyn Evidence) -> Option<String> {
    if let Some(game) = rules.added.iter().find(|g| same_path(&g.exe, exe)) {
        return Some(game.name.clone());
    }
    let name = file_name(exe);
    if rules.ignored.iter().any(|g| same_path(&g.exe, exe)) || known.others.iter().any(|o| o.to_lowercase() == name) {
        return None;
    }
    if let Some((_, title)) = known.games.iter().find(|(file, _)| file.to_lowercase() == name) {
        return Some(title.clone());
    }
    if let Some(game) = evidence.installed().iter().find(|g| is_inside(exe, &g.folder)) {
        return Some(game.name.clone());
    }
    let folder = exe.parent()?;
    let stem = exe.file_stem()?.to_string_lossy().into_owned();
    let made_with_engine = known.engine_names.iter().any(|end| name.ends_with(&end.to_lowercase()))
        || known.engine_files.iter().any(|file| evidence.exists(&folder.join(file.replace("{name}", &stem))));
    (made_with_engine || evidence.windows_says_game(exe)).then(|| display_name(exe, evidence))
}

/// For programs that no store describes.
pub fn display_name(exe: &Path, evidence: &dyn Evidence) -> String {
    evidence.product_name(exe).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| {
        exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Juego".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Facts(Vec<Installed>, Vec<&'static str>);

    impl Evidence for Facts {
        fn installed(&self) -> &[Installed] {
            &self.0
        }
        fn windows_says_game(&self, exe: &Path) -> bool {
            exe.ends_with("arcade.exe")
        }
        fn product_name(&self, exe: &Path) -> Option<String> {
            exe.ends_with("arcade.exe").then(|| "Arcade Deluxe ".into())
        }
        fn exists(&self, path: &Path) -> bool {
            self.1.iter().any(|p| Path::new(p) == path)
        }
    }

    fn name_of(exe: &str, rules: &GameRules) -> Option<String> {
        let facts = Facts(
            vec![Installed { name: "Portal".into(), folder: r"C:\Steam\common\Portal".into() }],
            vec![r"D:\Mine\harpoon.pck", r"D:\Other\UnityPlayer.dll"],
        );
        recognise(Path::new(exe), rules, &KnownPrograms::bundled(), &facts)
    }

    #[test]
    fn every_kind_of_evidence_counts() {
        let rules = GameRules::default();
        assert_eq!(name_of(r"c:\steam\COMMON\Portal\bin\hl2.exe", &rules).as_deref(), Some("Portal"));
        assert_eq!(name_of(r"C:\Steam\common\Portal 2\portal2.exe", &rules), None);
        assert_eq!(name_of(r"D:\Mine\harpoon.exe", &rules).as_deref(), Some("harpoon"));
        assert_eq!(name_of(r"D:\Other\thing.exe", &rules).as_deref(), Some("thing"));
        assert_eq!(name_of(r"E:\arcade.exe", &rules).as_deref(), Some("Arcade Deluxe"));
        assert_eq!(name_of(r"E:\Game\Binaries\Win64\Shooter-Win64-Shipping.exe", &rules).as_deref(), Some("Shooter-Win64-Shipping"));
        assert_eq!(name_of(r"C:\Windows\explorer.exe", &rules), None);
    }

    #[test]
    fn the_user_has_the_last_word() {
        let game = |exe: &str| Game { name: "Mío".into(), exe: exe.into() };
        let rules = GameRules { added: vec![game(r"C:\Tools\notepad.exe")], ignored: vec![game(r"E:\Arcade.exe")] };
        assert_eq!(name_of(r"c:\tools\Notepad.exe", &rules).as_deref(), Some("Mío"));
        assert_eq!(name_of(r"E:\arcade.exe", &rules), None);
    }
}
