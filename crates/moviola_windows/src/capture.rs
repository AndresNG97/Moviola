//! Pictures of a window or a monitor, taken from the Windows compositor. Nothing is injected into the
//! game, so there is nothing for an anti-cheat to dislike.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use anyhow::{Context, Result};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND},
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::IDXGIDevice, Gdi::HMONITOR},
        System::{
            Threading::{CreateEventW, SetEvent},
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
            },
        },
    },
    core::{Interface, factory},
};

use crate::{clock, desktop::{self, Area}, gpu::Gpu};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const TEXTURES: i32 = 3;

/// Handles are plain numbers here so that they can travel between threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Window(isize),
    Monitor(isize),
    /// The monitor, but only while this window is in front. For games that take over the screen
    /// in a way that cannot be captured as a window.
    MonitorBehind { monitor: isize, window: isize },
}

pub fn hwnd(window: isize) -> HWND {
    HWND(window as *mut _)
}

pub struct Capture {
    source: Source,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    arrived: Signal,
    closed: Arc<AtomicBool>,
    crop: Area,
    checked: i64,
}

pub struct Picture {
    pub texture: ID3D11Texture2D,
    /// The part that matters.
    pub crop: Area,
    pub time: i64,
    /// Gives the texture back to Windows when dropped.
    _frame: Frame,
}

struct Frame(Direct3D11CaptureFrame);

impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

impl Capture {
    pub fn start(gpu: &Gpu, source: Source, fps: u32, cursor: bool) -> Result<Self> {
        unsafe {
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match source {
                Source::Window(window) => interop.CreateForWindow(hwnd(window)),
                Source::Monitor(monitor) | Source::MonitorBehind { monitor, .. } => interop.CreateForMonitor(HMONITOR(monitor as *mut _)),
            }
            .context("Windows no deja capturar esta ventana")?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)?.cast()?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, TEXTURES, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(cursor)?;
            let _ = session.SetIsBorderRequired(false);
            // On a fast monitor, spares Windows the copies that nobody will use. Half the interval, because
            // asking for the exact one loses pictures when it does not match the monitor.
            let _ = session.SetMinUpdateInterval(TimeSpan { Duration: clock::SECOND / fps as i64 / 2 });

            let arrived = Signal::new()?;
            let wake = arrived.clone();
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                wake.set();
                Ok(())
            }))?;
            let closed = Arc::new(AtomicBool::new(false));
            let (gone, wake) = (closed.clone(), arrived.clone());
            item.Closed(&TypedEventHandler::new(move |_, _| {
                gone.store(true, Relaxed);
                wake.set();
                Ok(())
            }))?;
            session.StartCapture().context("Windows no deja capturar esta ventana")?;
            Ok(Self { source, device, pool, session, size, arrived, closed, crop: Area::default(), checked: 0 })
        }
    }

    /// Set whenever there is something to take.
    pub fn arrived(&self) -> HANDLE {
        self.arrived.handle()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Relaxed)
    }

    /// The newest picture, if there is one since the last call.
    pub fn take(&mut self) -> Result<Option<Picture>> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            newest = Some(Frame(frame));
        }
        let Some(frame) = newest else { return Ok(None) };
        if let Source::MonitorBehind { window, .. } = self.source
            && desktop::foreground() != Some(hwnd(window))
        {
            return Ok(None);
        }
        let size = frame.0.ContentSize()?;
        let resized = size != self.size;
        if resized && size.Width > 0 && size.Height > 0 {
            self.size = size;
            drop(frame);
            self.pool.Recreate(&self.device, FORMAT, TEXTURES, size)?;
            self.checked = 0;
            return Ok(None);
        }
        let time = frame.0.SystemRelativeTime()?.Duration;
        // Borders move without the size changing.
        if time - self.checked > clock::SECOND / 2 {
            self.checked = time;
            self.crop = self.useful_area();
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.0.Surface()?.cast()?;
        let texture = unsafe { access.GetInterface()? };
        Ok(Some(Picture { texture, crop: self.crop, time, _frame: frame }))
    }

    /// Leaves out the title bar and borders of windows.
    fn useful_area(&self) -> Area {
        let whole = Area { left: 0, top: 0, right: self.size.Width, bottom: self.size.Height };
        let Source::Window(window) = self.source else { return whole };
        let (Some(client), Some(outside)) = (desktop::client_area(hwnd(window)), desktop::visible_area(hwnd(window))) else {
            return whole;
        };
        let left = (client.left - outside.left).clamp(0, whole.right);
        let top = (client.top - outside.top).clamp(0, whole.bottom);
        let area = Area {
            left,
            top,
            right: (left + client.width()).min(whole.right),
            bottom: (top + client.height()).min(whole.bottom),
        };
        if area.is_empty() { whole } else { area }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// An event that several threads can hold.
#[derive(Clone)]
pub struct Signal(Arc<EventHandle>);

struct EventHandle(HANDLE);

// Events are made to be shared.
unsafe impl Send for EventHandle {}
unsafe impl Sync for EventHandle {}

impl Signal {
    /// Goes back to rest by itself after waking someone up.
    pub fn new() -> Result<Self> {
        Ok(Self(Arc::new(EventHandle(unsafe { CreateEventW(None, false, false, None)? }))))
    }

    pub fn set(&self) {
        unsafe {
            let _ = SetEvent(self.0.0);
        }
    }

    pub fn handle(&self) -> HANDLE {
        self.0.0
    }
}

impl Drop for EventHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
