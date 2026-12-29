//! Video compression in the dedicated circuit of the graphics card.

use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

use anyhow::{Context, Result, bail};
use moviola_core::{
    bitstream,
    media::{Codec, Packet, Track, VIDEO_RATE},
};
use windows::{
    Win32::{
        Graphics::Direct3D11::*,
        Media::MediaFoundation::*,
        System::{Com::CoTaskMemFree, Variant::VARIANT},
    },
    core::{GUID, Interface},
};

use crate::{
    clock,
    gpu::{Gpu, pack},
};

#[derive(Clone, Copy, Debug)]
pub struct EncoderSettings {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    /// Never goes over the bitrate, for files with a limited size.
    pub strict: bool,
}

/// Pictures that may wait for the encoder before new ones are given up.
const PATIENCE: usize = 4;
const TEXTURES: u32 = 12;
/// How often a clip can start, and be cut without losing quality.
const KEY_EVERY: i64 = clock::SECOND / 2;

/// Receives every compressed picture, and the decoder configuration found so far.
pub type Output = Box<dyn FnMut(Packet, &Option<Vec<u8>>) + Send>;

pub struct Encoder {
    shared: Arc<Shared>,
    pool: IMFVideoSampleAllocatorEx,
    worker: Option<JoinHandle<Result<()>>>,
    settings: EncoderSettings,
    last_key: Option<i64>,
    pub name: String,
}

struct Shared {
    transform: IMFTransform,
    control: Option<ICodecAPI>,
    queue: Mutex<Queue>,
}

// Asynchronous transforms are free-threaded by contract.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

#[derive(Default)]
struct Queue {
    /// Pictures that the encoder is ready to take.
    wanted: usize,
    waiting: VecDeque<(IMFSample, bool)>,
}

impl Shared {
    /// Hands over as much as the encoder accepts.
    fn feed(&self, queue: &mut Queue) -> Result<()> {
        while queue.wanted > 0
            && let Some((sample, key)) = queue.waiting.pop_front()
        {
            unsafe {
                if key && let Some(control) = &self.control {
                    let _ = control.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
                }
                self.transform.ProcessInput(0, &sample, 0).context("El codificador rechazó una imagen")?;
            }
            queue.wanted -= 1;
        }
        Ok(())
    }
}

/// A picture on its way to the encoder. The texture returns to the pool when nobody uses it.
#[derive(Clone)]
pub struct Canvas {
    sample: IMFSample,
    pub texture: ID3D11Texture2D,
    pub slice: u32,
}

// Only touched through the protected Direct3D context.
unsafe impl Send for Canvas {}

const ORIGINAL: GUID = GUID::from_u128(0x6d0c1f5a_52c1_4f0b_9a53_0e6b7f2f4c11);

impl Encoder {
    pub fn new(gpu: &Gpu, settings: EncoderSettings, output: Output) -> Result<Self> {
        let mut problem = None;
        for (activate, name) in candidates(settings.codec)? {
            match open(gpu, &activate, &settings) {
                Ok(shared) => return Self::run(gpu, Arc::new(shared), settings, name, output),
                Err(error) => problem = Some(error.context(name)),
            }
        }
        match problem {
            Some(error) => Err(error).context(format!("La gráfica no pudo preparar {}", settings.codec.label())),
            None => bail!("Tu gráfica no puede codificar {}", settings.codec.label()),
        }
    }

    fn run(gpu: &Gpu, shared: Arc<Shared>, settings: EncoderSettings, name: String, output: Output) -> Result<Self> {
        let pool = pool(gpu, &settings)?;
        let events: IMFMediaEventGenerator = shared.transform.cast()?;
        unsafe {
            shared.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)?;
            shared.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            shared.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        let courier = Courier { events, shared: shared.clone(), settings, output, configuration: None };
        let worker = thread::Builder::new().name("encoder".into()).spawn(move || courier.run())?;
        Ok(Self { shared, pool, worker: Some(worker), settings, last_key: None, name })
    }

    /// `None` when the graphics card is so busy that this picture has to be skipped.
    pub fn canvas(&self) -> Result<Option<Canvas>> {
        unsafe {
            let sample = match self.pool.AllocateSample() {
                Ok(sample) => sample,
                Err(error) if error.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(None),
                Err(error) => return Err(error).context("Falta memoria de vídeo"),
            };
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut texture: Option<ID3D11Texture2D> = None;
            buffer.GetResource(&ID3D11Texture2D::IID, &mut texture as *mut _ as *mut _)?;
            Ok(Some(Canvas { texture: texture.unwrap(), slice: buffer.GetSubresourceIndex()?, sample }))
        }
    }

    /// `slot` counts pictures at the nominal rate. The same canvas can be sent again later.
    /// `alone` asks for a picture that needs no other.
    pub fn submit(&mut self, canvas: &Canvas, slot: i64, alone: bool) -> Result<bool> {
        if self.worker.as_ref().is_none_or(|w| w.is_finished()) {
            return match self.worker.take().map(JoinHandle::join) {
                Some(Ok(Err(error))) => Err(error),
                _ => bail!("El codificador se detuvo"),
            };
        }
        let time = |slot: i64| slot * clock::SECOND / self.settings.fps as i64;
        let now = time(slot);
        let mut queue = self.shared.queue.lock().unwrap();
        if queue.waiting.len() >= PATIENCE {
            return Ok(false);
        }
        // Half a picture of margin: slots do not always divide a second exactly.
        let key = alone || self.last_key.is_none_or(|last| now - last >= KEY_EVERY - time(1) / 2);
        if key {
            self.last_key = Some(now);
        }
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&canvas.sample.GetBufferByIndex(0)?)?;
            // The pool gets the texture back only when this copy is released too.
            sample.SetUnknown(&ORIGINAL, &canvas.sample)?;
            sample.SetSampleTime(now)?;
            sample.SetSampleDuration(time(slot + 1) - now)?;
            queue.waiting.push_back((sample, key));
        }
        self.shared.feed(&mut queue)?;
        Ok(true)
    }

    /// Waits until everything submitted has come out.
    pub fn finish(mut self) -> Result<()> {
        while !self.shared.queue.lock().unwrap().waiting.is_empty() && self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
            thread::sleep(std::time::Duration::from_millis(1));
        }
        unsafe {
            self.shared.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.shared.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        match self.worker.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            _ => bail!("El codificador se detuvo"),
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if self.worker.is_some() {
            unsafe {
                // Wakes up the worker with an error, which ends it.
                if let Ok(shutdown) = self.shared.transform.cast::<IMFShutdown>() {
                    let _ = shutdown.Shutdown();
                }
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
        self.shared.queue.lock().unwrap().waiting.clear();
        unsafe {
            let _ = self.pool.UninitializeSampleAllocator();
        }
    }
}

/// Listens to the encoder and takes away what it finishes.
struct Courier {
    events: IMFMediaEventGenerator,
    shared: Arc<Shared>,
    settings: EncoderSettings,
    output: Output,
    configuration: Option<Vec<u8>>,
}

unsafe impl Send for Courier {}

impl Courier {
    fn run(mut self) -> Result<()> {
        loop {
            let event = match unsafe { self.events.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) } {
                Ok(event) => event,
                Err(error) if error.code() == MF_E_SHUTDOWN => return Ok(()),
                Err(error) => return Err(error).context("El codificador se detuvo"),
            };
            unsafe { event.GetStatus()?.ok().context("El codificador se detuvo")? };
            #[allow(non_upper_case_globals)]
            match MF_EVENT_TYPE(unsafe { event.GetType()? } as i32) {
                METransformNeedInput => {
                    let mut queue = self.shared.queue.lock().unwrap();
                    queue.wanted += 1;
                    self.shared.feed(&mut queue)?;
                }
                METransformHaveOutput => self.collect()?,
                METransformDrainComplete => return Ok(()),
                _ => {}
            }
        }
    }

    fn collect(&mut self) -> Result<()> {
        let mut status = 0;
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER::default()];
        let result = unsafe { self.shared.transform.ProcessOutput(0, &mut buffers, &mut status) };
        let [buffer] = buffers;
        drop(ManuallyDrop::into_inner(buffer.pEvents));
        let sample = ManuallyDrop::into_inner(buffer.pSample);
        match result {
            Ok(()) => {}
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => unsafe {
                let new = self.shared.transform.GetOutputAvailableType(0, 0)?;
                self.shared.transform.SetOutputType(0, &new, 0)?;
                return Ok(());
            },
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
            Err(error) => return Err(error).context("Falló la codificación del vídeo"),
        }
        let Some(sample) = sample else { return Ok(()) };
        let (time, key, data) = unsafe {
            let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            (sample.GetSampleTime()?, key, copy(&sample)?)
        };
        let slot = (time as f64 * self.settings.fps as f64 / clock::SECOND as f64).round() as i64;
        let data = bitstream::repack(self.settings.codec, &data, &mut self.configuration);
        let packet = Packet { track: Track::Video, time: slot * VIDEO_RATE as i64 / self.settings.fps as i64, key, data };
        (self.output)(packet, &self.configuration);
        Ok(())
    }
}

/// The bytes inside a sample.
pub fn copy(sample: &IMFSample) -> Result<Vec<u8>> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut start, None, Some(&mut length))?;
        let bytes = std::slice::from_raw_parts(start, length as usize).to_vec();
        buffer.Unlock()?;
        Ok(bytes)
    }
}

fn subtype(codec: Codec) -> GUID {
    match codec {
        Codec::H264 => MFVideoFormat_H264,
        Codec::Hevc => MFVideoFormat_HEVC,
        Codec::Av1 => MFVideoFormat_AV1,
    }
}

/// Whether some graphics card in this computer can compress with `codec`.
pub fn is_available(codec: Codec) -> bool {
    candidates(codec).is_ok_and(|c| !c.is_empty())
}

fn candidates(codec: Codec) -> Result<Vec<(IMFActivate, String)>> {
    let wanted = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: subtype(codec) };
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&wanted),
            &mut list,
            &mut count,
        )?;
        let mut found = Vec::new();
        for index in 0..count as usize {
            if let Some(activate) = (*list.add(index)).take() {
                let mut name = [0u16; 128];
                let _ = activate.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut name, None);
                found.push((activate, crate::desktop::text(&name)));
            }
        }
        CoTaskMemFree(Some(list.cast()));
        Ok(found)
    }
}

fn picture_type(settings: &EncoderSettings, subtype: &GUID) -> Result<IMFMediaType> {
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(settings.width, settings.height))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pack(settings.fps, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(kind)
    }
}

fn open(gpu: &Gpu, activate: &IMFActivate, settings: &EncoderSettings) -> Result<Shared> {
    unsafe {
        let transform: IMFTransform = activate.ActivateObject()?;
        transform.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.media.as_raw() as usize)?;

        let control = transform.cast::<ICodecAPI>().ok();
        if let Some(control) = &control {
            let mode = if settings.strict { eAVEncCommonRateControlMode_CBR } else { eAVEncCommonRateControlMode_PeakConstrainedVBR };
            // Calm moments use less than the average, so that explosions can use more.
            let peak = if settings.strict { settings.bitrate } else { settings.bitrate / 2 * 3 };
            // The slowest mode keeps the circuit busy almost twice as long for a difference that cannot be seen
            // (0.04 VMAF points in a game). Worth it only when a file has to be small.
            let care = if settings.strict { 100 } else { 50 };
            // Not every encoder knows every option.
            for (option, value) in [
                (CODECAPI_AVEncCommonRateControlMode, mode.0 as u32),
                (CODECAPI_AVEncCommonMeanBitRate, settings.bitrate),
                (CODECAPI_AVEncCommonMaxBitRate, peak),
                (CODECAPI_AVEncCommonQualityVsSpeed, care),
                (CODECAPI_AVEncMPVDefaultBPictureCount, 0),
                (CODECAPI_AVEncMPVGOPSize, settings.fps * 2),
            ] {
                let result = control.SetValue(&option, &VARIANT::from(value));
                if std::env::var_os("MOVIOLA_VERBOSE").is_some() {
                    eprintln!("encoder option {option:?} = {value}: {result:?}");
                }
            }
        }

        let output = picture_type(settings, &subtype(settings.codec))?;
        output.SetUINT32(&MF_MT_AVG_BITRATE, settings.bitrate)?;
        let profile = match settings.codec {
            Codec::H264 => eAVEncH264VProfile_High.0,
            Codec::Hevc => eAVEncH265VProfile_Main_420_8.0,
            Codec::Av1 => eAVEncAV1VProfile_Main_420_8.0,
        };
        output.SetUINT32(&MF_MT_VIDEO_PROFILE, profile as u32)?;
        transform.SetOutputType(0, &output, 0).context("Este tamaño o estos FPS no están soportados")?;
        transform.SetInputType(0, &picture_type(settings, &MFVideoFormat_NV12)?, 0)?;
        Ok(Shared { transform, control, queue: Mutex::default() })
    }
}

fn pool(gpu: &Gpu, settings: &EncoderSettings) -> Result<IMFVideoSampleAllocatorEx> {
    unsafe {
        let mut pool: Option<IMFVideoSampleAllocatorEx> = None;
        MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut pool as *mut _ as *mut _)?;
        let pool = pool.unwrap();
        pool.SetDirectXManager(&gpu.media)?;
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 2)?;
        let attributes = attributes.unwrap();
        let bind = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0;
        attributes.SetUINT32(&MF_SA_D3D11_BINDFLAGS, bind as u32)?;
        attributes.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32)?;
        pool.InitializeSampleAllocatorEx(4, TEXTURES, &attributes, &picture_type(settings, &MFVideoFormat_NV12)?)
            .context("Falta memoria de vídeo")?;
        Ok(pool)
    }
}
