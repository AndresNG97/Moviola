//! Small questions to the operating system.

use std::{ffi::OsStr, path::PathBuf};

use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::*,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{PCWSTR, w},
};

pub fn steam_folder() -> Option<PathBuf> {
    let mut buffer = [0u16; 512];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Valve\\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (result == ERROR_SUCCESS).then(|| crate::desktop::text(&buffer).into())
}

/// Opens a folder, page or program link with whatever the user has chosen for it.
pub fn open(target: impl AsRef<OsStr>) {
    let target = crate::wide(target);
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(target.as_ptr()), None, None, SW_SHOWNORMAL) };
}

/// Opens the folder with that file selected.
pub fn reveal(file: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    // Explorer has its own idea of quotes.
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())).spawn();
}

/// To the recycle bin, from where it can come back.
pub fn recycle(file: &std::path::Path) -> anyhow::Result<()> {
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    let mut names = crate::wide(file);
    names.push(0);
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
    let mut operation =
        SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(names.as_ptr()), fFlags: flags.0 as u16, ..Default::default() };
    let result = unsafe { SHFileOperationW(&mut operation) };
    anyhow::ensure!(result == 0 && !operation.fAnyOperationsAborted.as_bool(), "No se pudo borrar: puede que otro programa lo esté usando");
    Ok(())
}

/// Year, month, day, hour and minute on the clock of the user.
pub fn local_time(time: std::time::SystemTime) -> Option<(u16, u16, u16, u16, u16)> {
    use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    const FROM_1601: u64 = 11_644_473_600;
    let elapsed = time.duration_since(std::time::SystemTime::UNIX_EPOCH).ok()?;
    let ticks = (elapsed.as_secs() + FROM_1601) * 10_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut universal, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&file, &mut universal).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &universal, &mut local).ok()?;
    }
    Some((local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute))
}
