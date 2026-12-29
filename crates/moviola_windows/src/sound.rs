//! What a program plays, what the whole computer plays and what the microphone hears.

use anyhow::{Context, Result};
use moviola_core::{media::AUDIO_RATE, mixer::Frame};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::*,
        System::{
            Com::{BLOB, CLSCTX_ALL, CoCreateInstance, IAgileObject, IAgileObject_Impl, STGM_READ, StructuredStorage::*},
            Threading::WaitForSingleObject,
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, HSTRING, IUnknown, Interface, Ref, Result as WinResult, implement},
};

use crate::{capture::Signal, clock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A process and everything it started.
    Program(u32),
    /// Everything except this very program, so that its own sounds never end up in a clip.
    Computer,
    /// `None` is the one chosen in Windows.
    Microphone(Option<String>),
}

pub struct Listener {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

const BUFFER: i64 = clock::SECOND / 5;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

impl Listener {
    pub fn open(origin: &Origin) -> Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: 2,
            nSamplesPerSec: AUDIO_RATE,
            nAvgBytesPerSec: AUDIO_RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        unsafe {
            let (client, flags) = match origin {
                Origin::Program(process) => (loopback(*process, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)?, AUDCLNT_STREAMFLAGS_LOOPBACK),
                Origin::Computer => (loopback(std::process::id(), PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)?, AUDCLNT_STREAMFLAGS_LOOPBACK),
                Origin::Microphone(id) => (microphone(id.as_deref())?, 0),
            };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags | convert, BUFFER, 0, &format, None).context("No se pudo escuchar el sonido")?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture })
        }
    }

    /// Everything heard since the last call, with the instant of the first frame of each piece.
    pub fn read(&self, mut heard: impl FnMut(i64, &[Frame])) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0u64);
                self.capture.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut time))?;
                if count > 0 {
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    let unknown = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 || time == 0;
                    let time = if unknown { clock::now() } else { time as i64 };
                    if !silent {
                        heard(time, std::slice::from_raw_parts(data.cast::<Frame>(), count as usize));
                    }
                }
                self.capture.ReleaseBuffer(count)?;
            }
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Ready(Signal);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> WinResult<()> {
        self.0.set();
        Ok(())
    }
}

impl IAgileObject_Impl for Ready_Impl {}

fn loopback(process: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<IAudioClient> {
    let mut parameters = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: process, ProcessLoopbackMode: mode },
        },
    };
    let blob = BLOB { cbSize: size_of_val(&parameters) as u32, pBlobData: &mut parameters as *mut _ as *mut u8 };
    // It borrows `parameters`: letting Windows free it would be a mistake.
    let variant = std::mem::ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { blob },
            }),
        },
    });
    unsafe {
        let done = Signal::new()?;
        let handler: IActivateAudioInterfaceCompletionHandler = Ready(done.clone()).into();
        let operation =
            ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*variant), &handler)?;
        WaitForSingleObject(done.handle(), 5000);
        let (mut result, mut client) = (HRESULT(0), None::<IUnknown>);
        operation.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        Ok(client.context("Windows no dio acceso al sonido")?.cast()?)
    }
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { Ok(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?) }
}

fn microphone(id: Option<&str>) -> Result<IAudioClient> {
    unsafe {
        let devices = devices()?;
        let chosen = id.and_then(|id| devices.GetDevice(&HSTRING::from(id)).ok());
        let device = match chosen {
            Some(device) => device,
            None => devices.GetDefaultAudioEndpoint(eCapture, eConsole).context("No hay ningún micrófono")?,
        };
        Ok(device.Activate(CLSCTX_ALL, None)?)
    }
}

/// Identifier and name of every microphone that is plugged in.
pub fn microphones() -> Vec<(String, String)> {
    let list = || -> Result<Vec<(String, String)>> {
        unsafe {
            let devices = devices()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mut found = Vec::new();
            for index in 0..devices.GetCount()? {
                let device = devices.Item(index)?;
                let id = device.GetId()?;
                let text = id.to_string()?;
                windows::Win32::System::Com::CoTaskMemFree(Some(id.0.cast()));
                let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
                found.push((text, name));
            }
            Ok(found)
        }
    };
    list().unwrap_or_default()
}
