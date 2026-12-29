use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::*,
            Dxgi::IDXGIDevice,
        },
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::Interface,
};

/// One Direct3D device shared by the capture, the scaler and the encoder, so pictures never leave video memory.
#[derive(Clone)]
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub media: IMFDXGIDeviceManager,
}

impl Gpu {
    pub fn new() -> Result<Self> {
        unsafe {
            // Already initialised with another mode is fine: Media Foundation works in both.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).context("Media Foundation no está disponible")?;
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .context("No se pudo abrir la tarjeta gráfica")?;
            let (device, context) = (device.unwrap(), context.unwrap());
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            // The little work done here must not wait behind a game that fills the card.
            let _ = device.cast::<IDXGIDevice>()?.SetGPUThreadPriority(7);

            let (mut token, mut media) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut media)?;
            let media = media.unwrap();
            media.ResetDevice(&device, token)?;
            Ok(Self { device, context, media })
        }
    }

    pub fn is_lost(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason().is_err() }
    }

    pub fn texture(&self, description: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
        let mut texture = None;
        unsafe { self.device.CreateTexture2D(description, None, Some(&mut texture)).context("Falta memoria de vídeo")? };
        Ok(texture.unwrap())
    }

    pub fn describe(texture: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
        let mut description = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut description) };
        description
    }
}

pub fn pack(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

pub fn unpack(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}
