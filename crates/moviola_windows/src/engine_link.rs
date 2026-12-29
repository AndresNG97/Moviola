//! How the window talks to the engine: plain window messages, nothing listening on the network.

use std::path::Path;

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

use crate::process::quiet_command;

pub const HOST_CLASS: PCWSTR = w!("MoviolaEngineHost");
pub const COMMAND_MESSAGE: u32 = WM_APP + 1;
pub const ENGINE_EXE: &str = "moviola-engine.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Read the settings again.
    Reload,
    Quit,
    /// Save this many seconds.
    Clip(u32),
    ToggleRecording,
    /// Let keys through to the window, which is asking for one.
    HoldKeys(bool),
}

impl Command {
    fn encode(self) -> (usize, isize) {
        match self {
            Self::Reload => (1, 0),
            Self::Quit => (2, 0),
            Self::Clip(seconds) => (3, seconds as isize),
            Self::ToggleRecording => (4, 0),
            Self::HoldKeys(on) => (5, on as isize),
        }
    }

    pub fn decode(code: usize, value: isize) -> Option<Self> {
        Some(match code {
            1 => Self::Reload,
            2 => Self::Quit,
            3 => Self::Clip(value.clamp(1, 3600) as u32),
            4 => Self::ToggleRecording,
            5 => Self::HoldKeys(value != 0),
            _ => return None,
        })
    }
}

fn host() -> Option<HWND> {
    unsafe { FindWindowW(HOST_CLASS, None).ok() }
}

pub fn process_id() -> Option<u32> {
    crate::desktop::process_of(host()?)
}

pub fn send(command: Command) -> bool {
    let (code, value) = command.encode();
    host().is_some_and(|h| unsafe { PostMessageW(Some(h), COMMAND_MESSAGE, WPARAM(code), LPARAM(value)).is_ok() })
}

/// Applies the saved settings, starting the engine if it is not there.
pub fn apply(engine: &Path) -> Result<()> {
    if !send(Command::Reload) {
        quiet_command(engine).spawn().with_context(|| format!("No se pudo abrir {}", engine.display()))?;
    }
    Ok(())
}
