//! What the engine tells the window, through a small file.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{games::Game, storage};

pub const STATUS_FILE: &str = "status.json";
const RECENT_APPS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub state: State,
    /// Name of what is being captured.
    pub target: Option<String>,
    /// Size of the picture before scaling it.
    pub native: Option<(u32, u32)>,
    pub encoder: Option<String>,
    /// Seconds since 1970, while a recording is running.
    pub recording_since: Option<u64>,
    pub last_saved: Option<PathBuf>,
    /// Changes with every new file.
    pub saved: u32,
    pub problem: Option<String>,
    /// Programs that were in front lately and are not games, newest first.
    pub recent: Vec<Game>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Waiting,
    Capturing,
    Paused,
    Failed,
}

impl Status {
    pub fn load(root: &Path) -> Self {
        storage::read_json(&root.join(STATUS_FILE)).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        storage::write_json(&root.join(STATUS_FILE), self)
    }

    /// Returns whether it is news.
    pub fn remember(&mut self, app: Game) -> bool {
        if self.recent.iter().any(|g| crate::games::same_path(&g.exe, &app.exe)) {
            return false;
        }
        self.recent.insert(0, app);
        self.recent.truncate(RECENT_APPS);
        true
    }
}
