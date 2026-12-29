//! A small card over the game and a short sound, so that nobody wonders whether the key worked.
//! Neither of them ever appears in a clip.

use std::{f32::consts::TAU, sync::OnceLock, time::{Duration, Instant}};

use moviola_windows::desktop::{self, Area};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const VISIBLE: Duration = Duration::from_millis(2600);
const CARD: [u8; 3] = [0x16, 0x18, 0x1E];
const TITLE: [u8; 3] = [0xF4, 0xF5, 0xF7];
const DETAIL: [u8; 3] = [0x9A, 0x9F, 0xAC];
const GOOD: [u8; 3] = [0xBE, 0xF2, 0x4A];
const BAD: [u8; 3] = [0xF0, 0x5D, 0x5E];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Bad,
}

pub struct Notice {
    window: Option<HWND>,
    until: Option<Instant>,
}

impl Notice {
    pub fn new() -> Self {
        Self { window: None, until: None }
    }

    /// `over` is the window of the game, to use its monitor.
    pub fn show(&mut self, over: Option<HWND>, title: &str, detail: &str, tone: Tone) {
        let monitor = over.and_then(desktop::monitor_of).or_else(|| desktop::monitors().into_iter().next());
        let Some(monitor) = monitor else { return };
        if self.window.is_none() {
            self.window = create().ok();
        }
        if let Some(window) = self.window {
            draw(window, monitor.area, monitor.handle, title, detail, tone);
            self.until = Some(Instant::now() + VISIBLE);
        }
    }

    /// Time left on screen, hiding it when there is none.
    pub fn left(&mut self) -> Option<Duration> {
        let left = self.until?.saturating_duration_since(Instant::now());
        if left.is_zero() {
            // Destroyed instead of hidden: a window on top may keep a game from drawing directly.
            if let Some(window) = self.window.take() {
                unsafe {
                    let _ = DestroyWindow(window);
                }
            }
            self.until = None;
            return None;
        }
        Some(left)
    }
}

fn create() -> windows::core::Result<HWND> {
    unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(window, message, w, l) }
    }
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        // Registering it twice only fails, which is fine.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: w!("MoviolaNotice"), ..Default::default() });
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(style, w!("MoviolaNotice"), w!("Moviola notice"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)?;
        if std::env::var_os("MOVIOLA_VERBOSE").is_none() {
            let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        }
        Ok(window)
    }
}

fn color(rgb: [u8; 3]) -> COLORREF {
    COLORREF(rgb[0] as u32 | (rgb[1] as u32) << 8 | (rgb[2] as u32) << 16)
}

fn draw(window: HWND, area: Area, monitor: isize, title: &str, detail: &str, tone: Tone) {
    unsafe {
        let (mut dpi, mut other) = (96, 96);
        let _ = GetDpiForMonitor(HMONITOR(monitor as *mut _), MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
        let px = |value: f32| (value * dpi as f32 / 96.0).round() as i32;

        let screen = GetDC(None);
        let canvas = CreateCompatibleDC(Some(screen));
        let font = |size: f32, face: PCWSTR| {
            CreateFontW(-px(size), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, face)
        };
        let (bold, regular) = (font(15.0, w!("Segoe UI Semibold")), font(13.0, w!("Segoe UI")));
        let width_of = |font: HFONT, text: &str| {
            SelectObject(canvas, font.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(canvas, &HSTRING::from(text), &mut size);
            size.cx
        };
        let room = px(420.0);
        let text_width = width_of(bold, title).max(width_of(regular, detail)).min(room);
        let (width, height) = (text_width + px(54.0), px(64.0));

        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the first row is the top one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(screen), &header, DIB_RGB_COLORS, &mut bits, None, 0) {
            SelectObject(canvas, bitmap.into());
            let mut whole = RECT { left: 0, top: 0, right: width, bottom: height };
            let brush = CreateSolidBrush(color(CARD));
            FillRect(canvas, &whole, brush);
            SetBkMode(canvas, TRANSPARENT);
            whole.left = px(36.0);
            whole.right = whole.left + room;
            for (font, text, ink, top) in [(bold, title, TITLE, 11.0), (regular, detail, DETAIL, 33.0)] {
                SelectObject(canvas, font.into());
                SetTextColor(canvas, color(ink));
                let mut line = RECT { top: px(top), ..whole };
                let mut text: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(canvas, &mut text, &mut line, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            }
            let _ = GdiFlush();

            let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (width * height) as usize);
            let ink = if tone == Tone::Good { GOOD } else { BAD };
            let (dot, radius) = ((px(19.0) as f32, height as f32 / 2.0), px(4.5) as f32);
            shape(pixels, width, height, px(12.0) as f32, dot, radius, ink);

            let (size, origin) = (SIZE { cx: width, cy: height }, POINT::default());
            let place = POINT { x: area.right - width - px(24.0), y: area.top + px(24.0) };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 245, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(window, Some(screen), Some(&place), Some(&size), Some(canvas), Some(&origin), COLORREF(0), Some(&blend), ULW_ALPHA);
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = DeleteObject(brush.into());
            let _ = DeleteDC(canvas);
            let _ = DeleteObject(bitmap.into());
        } else {
            let _ = DeleteDC(canvas);
        }
        let _ = DeleteObject(bold.into());
        let _ = DeleteObject(regular.into());
        ReleaseDC(None, screen);
    }
}

/// Rounds the corners and paints the coloured dot. Pixels are blue, green, red, alpha.
fn shape(pixels: &mut [[u8; 4]], width: i32, height: i32, corner: f32, dot: (f32, f32), radius: f32, ink: [u8; 3]) {
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = ((index as i32 % width) as f32 + 0.5, (index as i32 / width) as f32 + 0.5);
        let near = (1.0 + radius - (x - dot.0).hypot(y - dot.1)).clamp(0.0, 1.0);
        let edge = |v: f32, length: f32| (corner - v).max(v - (length - corner)).max(0.0);
        let inside = (corner + 0.5 - edge(x, width as f32).hypot(edge(y, height as f32))).clamp(0.0, 1.0);
        for (channel, ink) in pixel.iter_mut().zip([ink[2], ink[1], ink[0]]) {
            let mixed = *channel as f32 * (1.0 - near) + ink as f32 * near;
            *channel = (mixed * inside).round() as u8;
        }
        pixel[3] = (inside * 255.0).round() as u8;
    }
}

/// Played by this process, whose sound is always left out of the captures.
pub fn play(tone: Tone) {
    static SOUNDS: OnceLock<[Vec<u8>; 2]> = OnceLock::new();
    let [good, bad] = SOUNDS.get_or_init(|| [melody(&[784.0, 1175.0]), melody(&[330.0, 262.0])]);
    let sound = if tone == Tone::Good { good } else { bad };
    unsafe {
        let _ = PlaySoundW(PCWSTR(sound.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

fn melody(notes: &[f32]) -> Vec<u8> {
    const RATE: u32 = 44_100;
    const STEP: usize = 3_600;
    let length = STEP * notes.len() + 7_000;
    let sample = |n: usize| -> i16 {
        let sound: f32 = notes
            .iter()
            .enumerate()
            .filter_map(|(index, pitch)| n.checked_sub(index * STEP).map(|n| (n as f32 / RATE as f32, pitch)))
            .map(|(t, pitch)| (t * pitch * TAU).sin() * (-t * 28.0).exp() * (t * 400.0).min(1.0))
            .sum();
        (sound * 0.16 * i16::MAX as f32) as i16
    };
    let mut file = b"RIFF".to_vec();
    file.extend((36 + length as u32 * 2).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((length as u32 * 2).to_le_bytes());
    (0..length).for_each(|n| file.extend(sample(n).to_le_bytes()));
    file
}
