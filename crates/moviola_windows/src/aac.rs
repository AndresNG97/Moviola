//! Sound compression. It costs so little that the processor does it.

use std::mem::ManuallyDrop;

use anyhow::{Context, Result};
use moviola_core::{
    media::{AUDIO_BLOCK, AUDIO_RATE, Packet, Track},
    mixer::Frame,
};
use windows::Win32::{
    Media::MediaFoundation::*,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
};

use crate::{clock, encoder::copy};

pub struct AacEncoder {
    transform: IMFTransform,
    blocks: i64,
    packets: i64,
}

impl AacEncoder {
    /// `bitrate` has to be 96, 128, 160 or 192 kbps.
    pub fn new(bitrate: u32) -> Result<Self> {
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER).context("Falta el codificador de sonido de Windows")?;
            let kind = |subtype| -> Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE)?;
                kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                Ok(kind)
            };
            let input = kind(&MFAudioFormat_PCM)?;
            input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_RATE * 4)?;
            let output = kind(&MFAudioFormat_AAC)?;
            output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bitrate / 8)?;
            output.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            transform.SetInputType(0, &input, 0)?;
            transform.SetOutputType(0, &output, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self { transform, blocks: 0, packets: 0 })
        }
    }

    /// Blocks have to be consecutive, starting at zero.
    pub fn encode(&mut self, block: &[Frame; AUDIO_BLOCK], mut output: impl FnMut(Packet)) -> Result<()> {
        unsafe {
            let size = (AUDIO_BLOCK * 4) as u32;
            let buffer = MFCreateMemoryBuffer(size)?;
            let mut start = std::ptr::null_mut();
            buffer.Lock(&mut start, None, None)?;
            let samples = std::slice::from_raw_parts_mut(start.cast::<i16>(), AUDIO_BLOCK * 2);
            for (to, from) in samples.iter_mut().zip(block.as_flattened()) {
                *to = (from.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            }
            buffer.Unlock()?;
            buffer.SetCurrentLength(size)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            let time = |block: i64| block * AUDIO_BLOCK as i64 * clock::SECOND / AUDIO_RATE as i64;
            sample.SetSampleTime(time(self.blocks))?;
            sample.SetSampleDuration(time(1))?;
            self.blocks += 1;
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        self.collect(&mut output)
    }

    /// What was still inside.
    pub fn finish(mut self, mut output: impl FnMut(Packet)) -> Result<()> {
        unsafe {
            self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        self.collect(&mut output)
    }

    fn collect(&mut self, output: &mut impl FnMut(Packet)) -> Result<()> {
        loop {
            let data = unsafe {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(8192)?)?;
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(Some(sample.clone())), ..Default::default() }];
                let mut status = 0;
                let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
                let [buffer] = buffers;
                drop(ManuallyDrop::into_inner(buffer.pSample));
                drop(ManuallyDrop::into_inner(buffer.pEvents));
                match result {
                    Ok(()) => copy(&sample)?,
                    Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(error) => return Err(error).context("Falló la codificación del sonido"),
                }
            };
            // Measured with `examples/click.rs`: this encoder adds no delay of its own.
            let time = self.packets * AUDIO_BLOCK as i64;
            self.packets += 1;
            output(Packet { track: Track::Audio, time, key: true, data });
        }
    }
}
