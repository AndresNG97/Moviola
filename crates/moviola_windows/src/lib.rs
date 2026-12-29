//! Windows adapters: everything that touches Win32, Direct3D, Media Foundation or the sound system.
#![cfg(windows)]

pub mod aac;
pub mod autostart;
pub mod capture;
pub mod clock;
pub mod desktop;
pub mod encoder;
pub mod engine_link;
pub mod evidence;
pub mod gpu;
pub mod keyboard;
pub mod paths;
pub mod player;
pub mod process;
pub mod scaler;
pub mod session;
pub mod share;
pub mod sound;
pub mod system;
pub mod transcode;

/// Null-terminated UTF-16, kept alive by the caller while Windows reads it.
pub fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.as_ref().encode_wide().chain([0]).collect()
}
