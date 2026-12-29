//! Crops, scales and converts pictures with the part of the graphics card made for video,
//! which leaves the rest of it to the game.

use std::collections::HashMap;

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::*,
        },
    },
    core::{BOOL, Interface},
};

use crate::{desktop::Area, gpu::Gpu};

pub struct Scaler {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    shapes: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    output_size: (u32, u32),
    inputs: HashMap<(usize, u32), ID3D11VideoProcessorInputView>,
    outputs: HashMap<(usize, u32), ID3D11VideoProcessorOutputView>,
}

/// Capture and encoder reuse a handful of textures. More than this means that they were replaced.
const VIEWS: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Colors {
    /// What windows are made of.
    Rgb,
    /// What video is made of: BT.709, limited range.
    Video,
}

impl Colors {
    fn space(self) -> DXGI_COLOR_SPACE_TYPE {
        match self {
            Self::Rgb => DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            Self::Video => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
        }
    }
}

impl Scaler {
    pub fn new(gpu: &Gpu, input: ((u32, u32), Colors), output: ((u32, u32), Colors)) -> Result<Self> {
        let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
        let ((width, height), (output_width, output_height)) = (input.0, output.0);
        let description = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: width,
            InputHeight: height,
            OutputFrameRate: rate,
            OutputWidth: output_width,
            OutputHeight: output_height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };
        unsafe {
            let device: ID3D11VideoDevice = gpu.device.cast()?;
            let context: ID3D11VideoContext1 = gpu.context.cast()?;
            let shapes = device.CreateVideoProcessorEnumerator(&description).context("La gráfica no puede escalar vídeo")?;
            let processor = device.CreateVideoProcessor(&shapes, 0)?;
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // No sharpening nor other "improvements" of the driver.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, input.1.space());
            context.VideoProcessorSetOutputColorSpace1(&processor, output.1.space());
            let whole = RECT { left: 0, top: 0, right: output_width as i32, bottom: output_height as i32 };
            context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&whole));
            let black = D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { RGBA: D3D11_VIDEO_COLOR_RGBA { R: 0.0, G: 0.0, B: 0.0, A: 1.0 } } };
            context.VideoProcessorSetOutputBackgroundColor(&processor, false, &black);
            Ok(Self { device, context, shapes, processor, output_size: output.0, inputs: HashMap::new(), outputs: HashMap::new() })
        }
    }

    /// Takes `crop` out of the input and fits it in the output without deforming it.
    pub fn run(&mut self, input: (&ID3D11Texture2D, u32), crop: Area, output: (&ID3D11Texture2D, u32)) -> Result<()> {
        let source = RECT { left: crop.left, top: crop.top, right: crop.right, bottom: crop.bottom };
        let target = fit(crop.size(), self.output_size);
        let input = self.input(input.0, input.1)?;
        let output = self.output(output.0, output.1)?;
        unsafe {
            self.context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&source));
            self.context.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&target));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: BOOL(1), ..Default::default() };
            stream.pInputSurface = std::mem::ManuallyDrop::new(Some(input));
            let result = self.context.VideoProcessorBlt(&self.processor, &output, 0, &[stream.clone()]);
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            result.context("La gráfica no pudo convertir la imagen")
        }
    }

    fn input(&mut self, texture: &ID3D11Texture2D, slice: u32) -> Result<ID3D11VideoProcessorInputView> {
        let key = (texture.as_raw() as usize, slice);
        if let Some(view) = self.inputs.get(&key) {
            return Ok(view.clone());
        }
        let description = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice } },
        };
        let mut view = None;
        unsafe { self.device.CreateVideoProcessorInputView(texture, &self.shapes, &description, Some(&mut view))? };
        // A view keeps its texture alive, so an address is never reused while it is here.
        if self.inputs.len() >= VIEWS {
            self.inputs.clear();
        }
        Ok(self.inputs.entry(key).or_insert(view.unwrap()).clone())
    }

    fn output(&mut self, texture: &ID3D11Texture2D, slice: u32) -> Result<ID3D11VideoProcessorOutputView> {
        let key = (texture.as_raw() as usize, slice);
        if let Some(view) = self.outputs.get(&key) {
            return Ok(view.clone());
        }
        let mut description = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        if Gpu::describe(texture).ArraySize > 1 {
            description.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
            description.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 };
        }
        let mut view = None;
        unsafe { self.device.CreateVideoProcessorOutputView(texture, &self.shapes, &description, Some(&mut view))? };
        if self.outputs.len() >= VIEWS {
            self.outputs.clear();
        }
        Ok(self.outputs.entry(key).or_insert(view.unwrap()).clone())
    }
}

/// The largest centred rectangle with the shape of `content`. A pixel of difference fills everything.
fn fit(content: (u32, u32), room: (u32, u32)) -> RECT {
    let (width, height) = (content.0.max(1) as f64, content.1.max(1) as f64);
    let scale = (room.0 as f64 / width).min(room.1 as f64 / height);
    let size = |length: f64, room: u32| {
        let length = (length * scale).round() as i32 & !1;
        if room as i32 - length <= 2 { room as i32 } else { length }
    };
    let (width, height) = (size(width, room.0), size(height, room.1));
    let (left, top) = ((room.0 as i32 - width) / 2 & !1, (room.1 as i32 - height) / 2 & !1);
    RECT { left, top, right: left + width, bottom: top + height }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_shapes_get_bars() {
        let rect = |r: RECT| (r.left, r.top, r.right, r.bottom);
        assert_eq!(rect(fit((2560, 1440), (1920, 1080))), (0, 0, 1920, 1080));
        assert_eq!(rect(fit((1367, 769), (1366, 768))), (0, 0, 1366, 768));
        assert_eq!(rect(fit((1024, 768), (1920, 1080))), (240, 0, 1680, 1080));
    }
}
