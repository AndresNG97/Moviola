//! Plays a clip, with its sound, handing out pictures that any interface can paint.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        },
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{BSTR, Interface, Result as WinResult, implement},
};

use crate::gpu::Gpu;

pub struct Player {
    gpu: Gpu,
    engine: IMFMediaEngineEx,
    events: Arc<Events>,
    surface: Option<Surface>,
    max_width: u32,
    /// The player says so when a new picture is ready; after a seek it has to be asked for anyway.
    refresh: bool,
    last_tick: i64,
}

struct Surface {
    size: (u32, u32),
    target: ID3D11Texture2D,
    readable: ID3D11Texture2D,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct Events {
    ready: AtomicBool,
    seeked: AtomicBool,
    ended: AtomicBool,
    problem: Mutex<Option<String>>,
    wake: Mutex<Option<Box<dyn Fn() + Send>>>,
}

#[implement(IMFMediaEngineNotify)]
struct Listener(Arc<Events>);

impl IMFMediaEngineNotify_Impl for Listener_Impl {
    fn EventNotify(&self, event: u32, detail: usize, _: u32) -> WinResult<()> {
        let events = &self.0;
        #[allow(non_upper_case_globals)]
        match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDDATA => {
                events.ready.store(true, Relaxed);
                events.seeked.store(true, Relaxed);
            }
            MF_MEDIA_ENGINE_EVENT_SEEKED => events.seeked.store(true, Relaxed),
            MF_MEDIA_ENGINE_EVENT_ENDED => events.ended.store(true, Relaxed),
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                let text = match MF_MEDIA_ENGINE_ERR(detail as i32) {
                    MF_MEDIA_ENGINE_ERR_DECODE | MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED => "Windows no tiene decodificador para este vídeo",
                    _ => "No se puede reproducir este vídeo",
                };
                events.problem.lock().unwrap().get_or_insert(text.into());
            }
            _ => return Ok(()),
        }
        if let Some(wake) = &*events.wake.lock().unwrap() {
            wake();
        }
        Ok(())
    }
}

impl Player {
    /// `wake` is called from another thread when something changes.
    pub fn open(path: &Path, max_width: u32, wake: impl Fn() + Send + 'static) -> Result<Self> {
        let gpu = Gpu::new()?;
        let events = Arc::new(Events::default());
        *events.wake.lock().unwrap() = Some(Box::new(wake));
        unsafe {
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).context("Windows no tiene reproductor")?;
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 3)?;
            let attributes = attributes.unwrap();
            let listener: IMFMediaEngineNotify = Listener(events.clone()).into();
            attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &listener)?;
            attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &gpu.media)?;
            attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let engine: IMFMediaEngineEx = factory.CreateInstance(0, &attributes)?.cast()?;
            engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
            engine.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
            engine.Load()?;
            Ok(Self { gpu, engine, events, surface: None, max_width, refresh: false, last_tick: -1 })
        }
    }

    pub fn is_ready(&self) -> bool {
        self.events.ready.load(Relaxed)
    }

    pub fn problem(&self) -> Option<String> {
        self.events.problem.lock().unwrap().clone()
    }

    pub fn play(&self) {
        self.events.ended.store(false, Relaxed);
        unsafe {
            let _ = self.engine.Play();
        }
    }

    pub fn pause(&self) {
        unsafe {
            let _ = self.engine.Pause();
        }
    }

    pub fn is_playing(&self) -> bool {
        unsafe { !self.engine.IsPaused().as_bool() && !self.has_ended() }
    }

    pub fn has_ended(&self) -> bool {
        self.events.ended.load(Relaxed)
    }

    pub fn is_seeking(&self) -> bool {
        unsafe { self.engine.IsSeeking().as_bool() }
    }

    pub fn time(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    pub fn duration(&self) -> f64 {
        let seconds = unsafe { self.engine.GetDuration() };
        if seconds.is_finite() { seconds } else { 0.0 }
    }

    pub fn seek(&self, seconds: f64) {
        self.events.ended.store(false, Relaxed);
        unsafe {
            let _ = self.engine.SetCurrentTime(seconds.max(0.0));
        }
    }

    /// 0..=1.
    pub fn set_volume(&self, volume: f32) {
        unsafe {
            let _ = self.engine.SetVolume(volume.clamp(0.0, 1.0) as f64);
        }
    }

    /// The picture to paint now, as RGBA, when it is not the one from last time.
    pub fn picture(&mut self) -> Result<Option<((u32, u32), &[u8])>> {
        if !self.is_ready() {
            return Ok(None);
        }
        self.refresh |= self.events.seeked.swap(false, Relaxed);
        let tick = unsafe { self.engine.OnVideoStreamTick() };
        match tick {
            Ok(time) if time != self.last_tick || self.refresh => self.last_tick = time,
            _ => return Ok(None),
        }
        self.refresh = false;
        if self.surface.is_none() {
            self.surface = Some(self.create_surface()?);
        }
        let surface = self.surface.as_mut().unwrap();
        let (width, height) = surface.size;
        unsafe {
            let whole = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
            self.engine.TransferVideoFrame(&surface.target, None, &whole, None)?;
            self.gpu.context.CopyResource(&surface.readable, &surface.target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.gpu.context.Map(&surface.readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for (y, row) in surface.pixels.chunks_exact_mut(width as usize * 4).enumerate() {
                let line = std::slice::from_raw_parts((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), row.len());
                for (to, from) in row.chunks_exact_mut(4).zip(line.chunks_exact(4)) {
                    to.copy_from_slice(&[from[2], from[1], from[0], 255]);
                }
            }
            self.gpu.context.Unmap(&surface.readable, 0);
        }
        Ok(Some((surface.size, &surface.pixels)))
    }

    fn create_surface(&self) -> Result<Surface> {
        let (mut width, mut height) = (0, 0);
        unsafe { self.engine.GetNativeVideoSize(Some(&mut width), Some(&mut height))? };
        let (width, height) = (width.max(2), height.max(2));
        let used = width.min(self.max_width) & !1;
        let size = (used, (height as u64 * used as u64 / width as u64).max(2) as u32 & !1);
        let description = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let target = self.gpu.texture(&description)?;
        let readable = self.gpu.texture(&D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..description
        })?;
        Ok(Surface { size, target, readable, pixels: vec![0; (size.0 * size.1 * 4) as usize] })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.events.wake.lock().unwrap().take();
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}
