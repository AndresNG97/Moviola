//! The compressed pieces that travel from the encoders to the files.

use serde::{Deserialize, Serialize};

/// Ticks per second of video time. Every usual frame rate is a whole number of these.
pub const VIDEO_RATE: u32 = 90_000;
/// Ticks per second of audio time: one per sample.
pub const AUDIO_RATE: u32 = 48_000;
/// Samples in every AAC packet.
pub const AUDIO_BLOCK: usize = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    #[default]
    H264,
    Hevc,
    Av1,
}

impl Codec {
    pub const ALL: [Self; 3] = [Self::H264, Self::Hevc, Self::Av1];

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "H.265",
            Self::Av1 => "AV1",
        }
    }

    /// Bits this codec needs for the same picture, compared with H.264.
    pub fn appetite(self) -> f64 {
        match self {
            Self::H264 => 1.0,
            Self::Hevc => 0.7,
            Self::Av1 => 0.6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Video,
    Audio,
}

/// Times count from the start of the capture, in ticks of the packet's own track.
#[derive(Clone, Debug)]
pub struct Packet {
    pub track: Track,
    pub time: i64,
    pub key: bool,
    pub data: Vec<u8>,
}

pub fn video_to_audio(ticks: i64) -> i64 {
    (ticks as i128 * AUDIO_RATE as i128 / VIDEO_RATE as i128) as i64
}

pub fn seconds_to_video(seconds: f64) -> i64 {
    (seconds * VIDEO_RATE as f64).round() as i64
}
