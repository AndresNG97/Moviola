//! Hidden window that listens to Windows, the keys, the tray icon and the library window.

use std::{cell::RefCell, time::Duration};

use anyhow::{Context, Result};
use moviola_core::settings::length_label;
use moviola_windows::{
    engine_link::{COMMAND_MESSAGE, Command, HOST_CLASS},
    process::quiet_command,
};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const TRAY_MESSAGE: u32 = WM_APP + 2;
const WAKE_MESSAGE: u32 = WM_APP + 3;
const WINDOW_EXE: &str = "moviola.exe";
/// Resource number given by build.rs.
const ICON: usize = 1;

const MENU_OPEN: usize = 1;
const MENU_PAUSE: usize = 2;
const MENU_QUIT: usize = 3;
const MENU_RECORD: usize = 4;
const MENU_CLIP: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Quit,
    Command(Command),
    Key(usize),
    TogglePause,
    /// Another window came to the front.
    Foreground,
    /// Monitors changed.
    Display,
}

/// What the tray shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub tip: String,
    pub capturing: bool,
    pub recording: bool,
    pub paused: bool,
    pub clips: Vec<u32>,
}

// The window procedure only leaves notes here; the main loop acts on them.
thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static FACE: RefCell<Face> = RefCell::default();
    static SHELL_RESTARTED: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
}

fn note(event: Event) {
    EVENTS.with_borrow_mut(|events| events.push(event));
}

pub struct Host {
    pub window: HWND,
}

/// Interrupts the sleep of the main loop from any thread.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), WAKE_MESSAGE, WPARAM(0), LPARAM(0));
        }
    }
}

impl Host {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: HOST_CLASS,
                ..Default::default()
            });
            // Not message-only: those never hear about monitors or the shell.
            let window =
                CreateWindowExW(WS_EX_TOOLWINDOW, HOST_CLASS, w!("Moviola engine"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)
                    .context("No se pudo iniciar el motor")?;
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(foreground_changed), 0, 0, flags);
            add_tray_icon(window);
            Ok(Self { window })
        }
    }

    pub fn waker(&self) -> Waker {
        Waker(self.window.0 as isize)
    }

    pub fn pump(&self) -> Vec<Event> {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        EVENTS.take()
    }

    /// Until something happens, or for this long.
    pub fn sleep(&self, limit: Option<Duration>) {
        let limit = limit.map_or(u32::MAX, |l| l.as_millis().min(u32::MAX as u128 - 1) as u32);
        unsafe { MsgWaitForMultipleObjectsEx(None, limit, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }

    pub fn show(&self, face: Face) {
        let changed = FACE.with_borrow(|old| old.tip != face.tip);
        FACE.set(face);
        if changed {
            let mut icon = tray_icon(self.window);
            icon.uFlags = NIF_TIP;
            write_tip(&mut icon);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &icon);
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_icon(self.window));
        }
    }
}

unsafe extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    note(Event::Foreground);
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        COMMAND_MESSAGE => {
            match Command::decode(w.0, l.0) {
                Some(Command::Quit) => note(Event::Quit),
                Some(command) => note(Event::Command(command)),
                None => {}
            }
            return LRESULT(0);
        }
        TRAY_MESSAGE => {
            match l.0 as u32 & 0xFFFF {
                WM_LBUTTONUP => open_window(),
                WM_RBUTTONUP => show_menu(window),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_HOTKEY => note(Event::Key(w.0)),
        WM_DISPLAYCHANGE => note(Event::Display),
        WM_CLOSE | WM_ENDSESSION => {
            note(Event::Quit);
            return LRESULT(0);
        }
        _ if message != 0 && message == SHELL_RESTARTED.with(|m| *m) => add_tray_icon(window),
        _ => {}
    }
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn tray_icon(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

fn write_tip(icon: &mut NOTIFYICONDATAW) {
    let tip = FACE.with_borrow(|f| if f.tip.is_empty() { "Moviola".to_owned() } else { f.tip.clone() });
    let room = icon.szTip.len() - 1;
    for (slot, letter) in icon.szTip.iter_mut().take(room).zip(tip.encode_utf16()) {
        *slot = letter;
    }
}

fn add_tray_icon(window: HWND) {
    let mut icon = tray_icon(window);
    icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    icon.uCallbackMessage = TRAY_MESSAGE;
    write_tip(&mut icon);
    unsafe {
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        if let Ok(module) = GetModuleHandleW(None)
            && let Ok(image) = LoadImageW(Some(module.into()), PCWSTR(ICON as *const u16), IMAGE_ICON, width, height, LR_SHARED)
        {
            icon.hIcon = HICON(image.0);
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &icon);
    }
}

fn show_menu(window: HWND) {
    let face = FACE.with_borrow(Clone::clone);
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str, enabled: bool| {
            let state = if enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
            let _ = AppendMenuW(menu, state, id, &HSTRING::from(text));
        };
        let line = || _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        add(MENU_OPEN, "Abrir Moviola", true);
        line();
        for (index, seconds) in face.clips.iter().enumerate() {
            add(MENU_CLIP + index, &format!("Guardar los últimos {}", length_label(*seconds)), face.capturing);
        }
        add(MENU_RECORD, if face.recording { "Parar la grabación" } else { "Grabar desde ahora" }, face.capturing);
        line();
        add(MENU_PAUSE, if face.paused { "Reanudar" } else { "Pausar" }, true);
        add(MENU_QUIT, "Salir", true);
        let _ = SetMenuDefaultItem(menu, MENU_OPEN as u32, 0);
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Without the focus the menu would not close when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, cursor.x, cursor.y, None, window, None);
        let _ = DestroyMenu(menu);
        match choice.0 as usize {
            MENU_OPEN => open_window(),
            MENU_PAUSE => note(Event::TogglePause),
            MENU_QUIT => note(Event::Quit),
            MENU_RECORD => note(Event::Command(Command::ToggleRecording)),
            id if id >= MENU_CLIP => {
                if let Some(seconds) = face.clips.get(id - MENU_CLIP) {
                    note(Event::Command(Command::Clip(*seconds)));
                }
            }
            _ => {}
        }
    }
}

fn open_window() {
    if let Ok(engine) = std::env::current_exe() {
        let _ = quiet_command(engine.with_file_name(WINDOW_EXE)).spawn();
    }
}
