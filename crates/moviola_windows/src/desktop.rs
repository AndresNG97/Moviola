//! Windows and monitors.

use std::path::PathBuf;

use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, PCWSTR},
};

use crate::process;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width().max(0) as u32, self.height().max(0) as u32)
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Self {
        Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

#[derive(Clone, Debug)]
pub struct Monitor {
    /// Survives reboots and cable order, unlike `\\.\DISPLAY1`.
    pub key: String,
    pub handle: isize,
    pub area: Area,
    pub primary: bool,
}

pub fn use_real_pixels() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// The main one first.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if GetMonitorInfoW(handle, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
                list.push(Monitor {
                    key: monitor_key(&info.szDevice),
                    handle: handle.0 as isize,
                    area: info.monitorInfo.rcMonitor.into(),
                    primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| (!m.primary, m.area.left, m.area.top));
    list
}

fn monitor_key(device: &[u16]) -> String {
    let mut display = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let found = unsafe { EnumDisplayDevicesW(PCWSTR(device.as_ptr()), 0, &mut display, EDD_GET_DEVICE_INTERFACE_NAME) };
    if found.as_bool() && display.DeviceID[0] != 0 { text(&display.DeviceID) } else { text(device) }
}

/// The monitor a window is on.
pub fn monitor_of(window: HWND) -> Option<Monitor> {
    let handle = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    monitors().into_iter().find(|m| m.handle == handle)
}

pub fn exists(window: HWND) -> bool {
    unsafe { IsWindow(Some(window)).as_bool() }
}

pub fn is_minimized(window: HWND) -> bool {
    unsafe { IsIconic(window).as_bool() }
}

pub fn foreground() -> Option<HWND> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let root = unsafe { GetAncestor(window, GA_ROOT) };
    Some(if root.is_invalid() { window } else { root })
}

pub fn process_of(window: HWND) -> Option<u32> {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    (id != 0).then_some(id)
}

/// The part of the window where the program draws, in screen coordinates.
pub fn client_area(window: HWND) -> Option<Area> {
    unsafe {
        let mut inside = RECT::default();
        GetClientRect(window, &mut inside).ok()?;
        let mut corner = POINT::default();
        ClientToScreen(window, &mut corner).ok().ok()?;
        let area = Area { left: corner.x, top: corner.y, right: corner.x + inside.right, bottom: corner.y + inside.bottom };
        (!area.is_empty()).then_some(area)
    }
}

/// What Windows considers the window to be, without its shadow. Captures have this shape.
pub fn visible_area(window: HWND) -> Option<Area> {
    let mut bounds = RECT::default();
    unsafe {
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut bounds as *mut _ as *mut _, size_of::<RECT>() as u32).ok()?;
    }
    Some(Area::from(bounds)).filter(|a| !a.is_empty())
}

#[derive(Clone, Debug)]
pub struct AppWindow {
    pub window: isize,
    pub title: String,
    pub process: u32,
    pub exe: PathBuf,
}

impl AppWindow {
    pub fn handle(&self) -> HWND {
        HWND(self.window as *mut _)
    }
}

/// `None` for anything that is not an ordinary window of a program.
pub fn describe(window: HWND) -> Option<AppWindow> {
    unsafe {
        if !IsWindowVisible(window).as_bool() || !GetWindow(window, GW_OWNER).unwrap_or_default().is_invalid() {
            return None;
        }
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if style.contains(WS_EX_TOOLWINDOW) || style.contains(WS_EX_NOACTIVATE) || cloaked != 0 {
            return None;
        }
    }
    let mut title = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, &mut title) } as usize;
    let process = process_of(window)?;
    let exe = process::image_path(process)?;
    Some(AppWindow { window: window.0 as isize, title: String::from_utf16_lossy(&title[..length]), process, exe })
}

/// Ordinary windows, the nearest to the user first.
pub fn windows() -> Vec<AppWindow> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        if let Some(found) = describe(window) {
            unsafe { (*(list.0 as *mut Vec<AppWindow>)).push(found) };
        }
        true.into()
    }
    let mut list: Vec<AppWindow> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// The window where a program shows its picture: the largest one.
pub fn main_window(process: u32) -> Option<AppWindow> {
    let area = |w: &AppWindow| client_area(w.handle()).map_or(0, |a| a.width() as i64 * a.height() as i64);
    windows().into_iter().filter(|w| w.process == process && area(w) > 0).max_by_key(area)
}

/// For a program that is opened twice: shows the window that is already there.
pub fn bring_to_front(title: &str) {
    let title = crate::wide(title);
    unsafe {
        if let Ok(window) = FindWindowW(None, PCWSTR(title.as_ptr())) {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
    }
}

pub(crate) fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}
