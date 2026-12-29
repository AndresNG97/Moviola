//! Compresses a clip again, to make it small. Decoding, scaling and encoding all happen in the graphics card.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use moviola_core::{
    bitstream,
    library::{ClipInfo, DRAFT},
    media::{AUDIO_BLOCK, AUDIO_RATE, Codec, Packet, VIDEO_RATE},
    mixer::{Frame, Mixer},
    mp4::TrackFormat,
    recording::save_clip,
    replay::ReplayBuffer,
    shrink::Plan,
};
use windows::{
    Win32::{Graphics::Direct3D11::ID3D11Texture2D, Media::MediaFoundation::*},
    core::{GUID, Interface, PCWSTR},
};

use crate::{
    aac::AacEncoder,
    clock,
    desktop::Area,
    encoder::{Encoder, EncoderSettings, copy},
    gpu::Gpu,
    scaler::{Colors, Scaler},
    session::snapshot,
    wide,
};

/// Called with 0..=1; returning `false` cancels.
pub type Progress<'a> = &'a mut dyn FnMut(f32) -> bool;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

struct Reader {
    reader: IMFSourceReader,
    has_audio: bool,
}

struct Decoded {
    time: i64,
    texture: ID3D11Texture2D,
    slice: u32,
    /// Keeps the texture out of the decoder's hands.
    _sample: IMFSample,
}

impl Reader {
    fn open(gpu: &Gpu, path: &Path) -> Result<Self> {
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 3)?;
            let attributes = attributes.unwrap();
            attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &gpu.media)?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let url = wide(path);
            let reader = MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), &attributes).context("Windows no puede abrir este vídeo")?;
            let kind = |major: &GUID, sub: &GUID| -> Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
                kind.SetGUID(&MF_MT_SUBTYPE, sub)?;
                Ok(kind)
            };
            reader
                .SetCurrentMediaType(VIDEO, None, &kind(&MFMediaType_Video, &MFVideoFormat_NV12)?)
                .context("Este ordenador no tiene decodificador para este códec")?;
            let sound = kind(&MFMediaType_Audio, &MFAudioFormat_Float)?;
            sound.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            sound.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE)?;
            sound.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)?;
            let has_audio = reader.SetCurrentMediaType(AUDIO, None, &sound).is_ok();
            Ok(Self { reader, has_audio })
        }
    }

    fn seek(&self, seconds: f64) -> Result<()> {
        let position = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from((seconds * clock::SECOND as f64) as i64);
        unsafe { Ok(self.reader.SetCurrentPosition(&GUID::zeroed(), &position)?) }
    }

    /// `None` at the end.
    fn read(&self, stream: u32) -> Result<Option<(i64, IMFSample)>> {
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            unsafe { self.reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))? };
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                bail!("El vídeo está dañado");
            }
            if let Some(sample) = sample {
                return Ok(Some((time, sample)));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }

    fn picture(&self) -> Result<Option<Decoded>> {
        let Some((time, sample)) = self.read(VIDEO)? else { return Ok(None) };
        unsafe {
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast().context("La gráfica no pudo descomprimir el vídeo")?;
            let mut texture: Option<ID3D11Texture2D> = None;
            buffer.GetResource(&ID3D11Texture2D::IID, &mut texture as *mut _ as *mut _)?;
            let slice = buffer.GetSubresourceIndex()?;
            Ok(Some(Decoded { time, texture: texture.unwrap(), slice, _sample: sample }))
        }
    }
}

/// Writes the part of `source` between `from` and `to`, in seconds, following `plan`.
pub fn shrink(source: &Path, target: &Path, from: f64, to: f64, plan: Plan, progress: Progress) -> Result<()> {
    let info = ClipInfo::read(source)?;
    let to = to.min(info.seconds);
    ensure!(to > from, "El recorte está vacío");
    let gpu = Gpu::new()?;
    let reader = Reader::open(&gpu, source)?;
    reader.seek(from)?;

    let length = ((to - from) * VIDEO_RATE as f64) as i64;
    // The same pieces that save a clip from a game, with room for everything.
    let buffer = Arc::new(Mutex::new(ReplayBuffer::new(i64::MAX / 4, VIDEO_RATE as i64 / plan.fps as i64)));
    let format: Arc<Mutex<Option<TrackFormat>>> = Arc::default();
    let options = EncoderSettings {
        codec: Codec::H264,
        width: plan.width,
        height: plan.height,
        fps: plan.fps,
        bitrate: plan.video_bitrate,
        strict: true,
    };
    let (sink, description) = (buffer.clone(), format.clone());
    let output = move |packet: Packet, configuration: &Option<Vec<u8>>| {
        if let Some(configuration) = configuration {
            description.lock().unwrap().get_or_insert_with(|| {
                let entry = bitstream::video_entry(Codec::H264, plan.width, plan.height, configuration);
                TrackFormat::video(plan.width, plan.height, entry)
            });
        }
        sink.lock().unwrap().push(packet);
    };
    let mut encoder = Encoder::new(&gpu, options, Box::new(output))?;

    let start = (from * clock::SECOND as f64) as i64;
    let end = (to * clock::SECOND as f64) as i64;
    let mut scaler: Option<Scaler> = None;
    let mut last_slot = -1;
    let whole = Area { left: 0, top: 0, right: info.width as i32, bottom: info.height as i32 };
    let mut sound = match reader.has_audio {
        true => Some(SoundTrack { encoder: AacEncoder::new(plan.audio_bitrate)?, mixer: Mixer::new(&[1.0], 0), start, end, heard: 0, done: false }),
        false => None,
    };
    while let Some(picture) = reader.picture()? {
        if picture.time >= end {
            break;
        }
        if !progress(((picture.time - start).max(0) as f64 / (end - start) as f64) as f32) {
            bail!("Cancelado");
        }
        // Seeking lands on an earlier picture. The last one before the start may still be on screen.
        let slot = ((picture.time - start) as f64 * plan.fps as f64 / clock::SECOND as f64).round() as i64;
        if slot <= last_slot || slot < 0 {
            continue;
        }
        // The first picture fills whatever is missing before it.
        let slot = if last_slot < 0 { 0 } else { slot };
        let canvas = loop {
            match encoder.canvas()? {
                Some(canvas) => break canvas,
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        };
        if scaler.is_none() {
            // Decoders work with sizes that are multiples of 16.
            let size = Gpu::describe(&picture.texture);
            scaler = Some(Scaler::new(&gpu, ((size.Width, size.Height), Colors::Video), ((plan.width, plan.height), Colors::Video))?);
        }
        scaler.as_mut().unwrap().run((&picture.texture, picture.slice), whole, (&canvas.texture, canvas.slice))?;
        while !encoder.submit(&canvas, slot, false)? {
            std::thread::sleep(Duration::from_millis(1));
        }
        last_slot = slot;
        if let Some(sound) = &mut sound {
            sound.advance(&reader, picture.time, &buffer)?;
        }
    }
    encoder.finish()?;
    let mut formats = vec![format.lock().unwrap().take().context("No salió ninguna imagen")?];
    if let Some(mut sound) = sound {
        sound.advance(&reader, end, &buffer)?;
        sound.encoder.finish(|packet| _ = buffer.lock().unwrap().push(packet))?;
        formats.push(TrackFormat::audio(bitstream::audio_entry(plan.audio_bitrate)));
    }

    let segments = buffer.lock().unwrap().last(length + VIDEO_RATE as i64, length);
    let draft = target.with_extension(DRAFT);
    let result = save_clip(&draft, &formats, &segments, length).and_then(|()| Ok(fs::rename(&draft, target)?));
    if result.is_err() {
        let _ = fs::remove_file(&draft);
    }
    result
}

struct SoundTrack {
    encoder: AacEncoder,
    mixer: Mixer,
    start: i64,
    end: i64,
    /// Frames read so far, counting from the start of the cut.
    heard: i64,
    done: bool,
}

impl SoundTrack {
    /// Processes the sound up to that instant of the original.
    fn advance(&mut self, reader: &Reader, time: i64, buffer: &Mutex<ReplayBuffer>) -> Result<()> {
        let frame = |t: i64| (t - self.start) * AUDIO_RATE as i64 / clock::SECOND;
        let limit = frame(time.min(self.end)) + AUDIO_BLOCK as i64;
        while !self.done && self.heard < limit {
            let Some((time, sample)) = reader.read(AUDIO)? else {
                self.done = true;
                break;
            };
            let bytes = copy(&sample)?;
            let frames: Vec<Frame> =
                bytes.chunks_exact(8).map(|b| [f32::from_ne_bytes(b[..4].try_into().unwrap()), f32::from_ne_bytes(b[4..].try_into().unwrap())]).collect();
            let at = frame(time);
            let early = ((-at).max(0) as usize).min(frames.len());
            self.mixer.push(0, at + early as i64, &frames[early..]);
            self.heard = at + frames.len() as i64;
        }
        let ready = if self.done { limit } else { self.heard.min(limit) };
        while let Some((_, block)) = self.mixer.pull(ready) {
            self.encoder.encode(&block, |packet| _ = buffer.lock().unwrap().push(packet))?;
        }
        Ok(())
    }
}

/// Pictures of a clip at several points, in order. Stops early when `picture` returns `false`.
pub fn pictures(path: &Path, seconds: &[f64], width: u32, mut picture: impl FnMut(image::RgbImage) -> bool) -> Result<()> {
    let info = ClipInfo::read(path)?;
    let gpu = Gpu::new()?;
    let reader = Reader::open(&gpu, path)?;
    for second in seconds {
        reader.seek(*second)?;
        let found = reader.picture()?.context("El vídeo está vacío")?;
        let size = (info.width, info.height);
        if !picture(snapshot(&gpu, (&found.texture, found.slice), Colors::Video, size, width)?) {
            break;
        }
    }
    Ok(())
}

/// Whether Windows can play this file here. Some codecs need an extension that may be missing.
pub fn can_decode(path: &Path) -> bool {
    Gpu::new().and_then(|gpu| Reader::open(&gpu, path)).is_ok()
}

/// Whether Windows can play what is compressed with `codec`.
pub fn can_play(codec: Codec) -> bool {
    let subtype = match codec {
        Codec::H264 => return true,
        Codec::Hevc => MFVideoFormat_HEVC,
        Codec::Av1 => MFVideoFormat_AV1,
    };
    let wanted = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: subtype };
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    unsafe {
        let flags = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_HARDWARE;
        if MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, flags, Some(&wanted), None, &mut list, &mut count).is_err() {
            return false;
        }
        for index in 0..count as usize {
            drop((*list.add(index)).take());
        }
        windows::Win32::System::Com::CoTaskMemFree(Some(list.cast()));
    }
    count > 0
}
