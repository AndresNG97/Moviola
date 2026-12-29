//! Taking a clip somewhere else: the clipboard and dragging it out of the window.

use std::path::Path;

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, POINT, WPARAM},
        System::{
            Com::IDataObject,
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{CF_HDROP, DROPEFFECT_COPY, OleInitialize},
        },
        UI::{
            Shell::{BHID_DataObject, DROPFILES, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop},
            WindowsAndMessaging::{FindWindowW, PostMessageW, WM_LBUTTONUP},
        },
    },
    core::PCWSTR,
};

use crate::wide;

/// Afterwards, Ctrl+V in Discord, WhatsApp or a folder pastes the file itself.
pub fn copy_file(path: &Path) -> Result<()> {
    // The list ends with an extra zero.
    let mut names = wide(path);
    names.push(0);
    let header = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, pt: POINT::default(), fNC: false.into(), fWide: true.into() };
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of::<DROPFILES>() + names.len() * 2)?;
        let start = GlobalLock(memory).cast::<u8>();
        std::ptr::write_unaligned(start.cast(), header);
        std::ptr::copy_nonoverlapping(names.as_ptr().cast::<u8>(), start.add(size_of::<DROPFILES>()), names.len() * 2);
        let _ = GlobalUnlock(memory);
        OpenClipboard(None).context("Otro programa está usando el portapapeles")?;
        let result = EmptyClipboard().and_then(|()| SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(memory.0))));
        let _ = CloseClipboard();
        result.context("No se pudo copiar el clip")?;
    }
    Ok(())
}

/// Lets the user drop the file on another program. Returns when the button is released.
pub fn drag_file(window_title: &str, path: &Path) -> Result<()> {
    let (title, path) = (wide(window_title), wide(path));
    unsafe {
        let _ = OleInitialize(None);
        let window: HWND = FindWindowW(None, PCWSTR(title.as_ptr()))?;
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let result = SHDoDragDrop(Some(window), &data, None, DROPEFFECT_COPY);
        // The release went to the other program: without this the window would think it is still pressed.
        let _ = PostMessageW(Some(window), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
        result?;
    }
    Ok(())
}
