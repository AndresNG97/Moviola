use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{games::GameRules, media::Codec, storage};

pub const SETTINGS_FILE: &str = "settings.json";

pub const LENGTHS: [u32; 9] = [5, 10, 15, 30, 60, 120, 300, 600, 1800];
pub const LONGEST: u32 = 3600;
pub const HEIGHTS: [Option<u32>; 6] = [None, Some(2160), Some(1440), Some(1080), Some(720), Some(480)];
pub const FRAME_RATES: [u32; 5] = [24, 30, 60, 120, 144];
pub const BITRATES: std::ops::RangeInclusive<u32> = 1..=150;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub capture: Capture,
    pub quality: Quality,
    /// The first one is the main clip.
    pub clips: Vec<ClipKey>,
    pub record_key: Option<Hotkey>,
    pub audio: Audio,
    pub games: GameRules,
    pub show_cursor: bool,
    pub show_notice: bool,
    pub play_sound: bool,
    /// `None`: the Moviola folder inside Videos.
    pub folder: Option<PathBuf>,
    /// Older video goes to disk when the buffer takes more than this.
    pub memory_mb: u32,
    pub paused: bool,
    /// Of the player in the window, 0..=1.
    pub player_volume: f32,
}

/// What the buffer follows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Capture {
    /// Whatever game is open, and nothing when there is none.
    #[default]
    Games,
    Screen {
        /// `None` is the main one.
        monitor: Option<String>,
    },
    App {
        exe: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quality {
    /// `None` keeps the size of the game.
    pub height: Option<u32>,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub codec: Codec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Light,
    Medium,
    High,
    Original,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Light, Self::Medium, Self::High, Self::Original];

    /// `native` is the size of what is being captured.
    pub fn quality(self, codec: Codec, native: (u32, u32)) -> Quality {
        let (height, fps) = match self {
            Self::Light => (Some(480), 30),
            Self::Medium => (Some(720), 60),
            Self::High => (Some(1080), 60),
            Self::Original => (None, 60),
        };
        let mut quality = Quality { height, fps, bitrate_mbps: 0, codec };
        quality.bitrate_mbps = quality.recommended_bitrate(native);
        quality
    }
}

impl Quality {
    pub fn preset(&self, native: (u32, u32)) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.quality(self.codec, native) == *self)
    }

    /// Size of the video for a picture of `native` pixels. Never enlarges, and always even.
    pub fn output_size(&self, native: (u32, u32)) -> (u32, u32) {
        let (width, height) = (native.0.max(2), native.1.max(2));
        let wanted = self.height.unwrap_or(height).min(height);
        let scaled = (width as u64 * wanted as u64 + height as u64 / 2) / height as u64;
        ((scaled as u32).max(2) & !1, wanted & !1)
    }

    /// Enough for the picture to look clean in fast games, without paying for what nobody sees.
    /// Follows what clip programs recommend: 20 Mbps for 1080p60 in H.264.
    pub fn recommended_bitrate(&self, native: (u32, u32)) -> u32 {
        let (width, height) = self.output_size(native);
        let pixels = (width as f64 * height as f64 / (1920.0 * 1080.0)).powf(0.85);
        let frames = (self.fps as f64 / 60.0).powf(0.6);
        ((20.0 * pixels * frames * self.codec.appetite()).round() as u32).clamp(*BITRATES.start(), *BITRATES.end())
    }

    /// Bytes that `seconds` of clip take, sound included.
    pub fn clip_size(&self, seconds: u32) -> u64 {
        (self.bitrate_mbps as u64 * 1_000_000 + Audio::BITRATE as u64) / 8 * seconds as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipKey {
    pub seconds: u32,
    pub key: Option<Hotkey>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Windows virtual key code.
    pub code: u32,
}

impl Hotkey {
    pub const F1: u32 = 0x70;

    pub fn function(number: u32) -> Self {
        Self { code: Self::F1 + number - 1, ..Default::default() }
    }

    pub fn is_plain(&self) -> bool {
        !(self.ctrl || self.alt || self.shift)
    }

    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        for (held, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Mayús")] {
            if held {
                parts.push(name.to_owned());
            }
        }
        parts.push(match self.code {
            0x70..=0x87 => format!("F{}", self.code - 0x6F),
            0x30..=0x39 | 0x41..=0x5A => char::from(self.code as u8).to_string(),
            0x60..=0x69 => format!("Num {}", self.code - 0x60),
            0x21 => "Re Pág".into(),
            0x22 => "Av Pág".into(),
            0x23 => "Fin".into(),
            0x24 => "Inicio".into(),
            0x2D => "Insert".into(),
            0x2E => "Supr".into(),
            code => format!("Tecla {code}"),
        });
        parts.join(" + ")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    /// Only what the captured program plays: no music, no calls.
    #[default]
    Captured,
    Everything,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Audio {
    pub sound: Sound,
    /// 1.0 leaves it as it is.
    pub volume: f32,
    pub microphone: bool,
    /// `None` is the one chosen in Windows.
    pub microphone_device: Option<String>,
    pub microphone_volume: f32,
}

impl Audio {
    pub const BITRATE: u32 = 192_000;
}

impl Default for Audio {
    fn default() -> Self {
        Self { sound: Sound::default(), volume: 1.0, microphone: false, microphone_device: None, microphone_volume: 1.0 }
    }
}

impl Default for Quality {
    fn default() -> Self {
        Preset::Original.quality(Codec::H264, (2560, 1440))
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            capture: Capture::default(),
            quality: Quality::default(),
            clips: vec![
                ClipKey { seconds: 30, key: Some(Hotkey::function(8)) },
                ClipKey { seconds: 120, key: Some(Hotkey { alt: true, ..Hotkey::function(8) }) },
            ],
            record_key: Some(Hotkey { alt: true, ..Hotkey::function(9) }),
            audio: Audio::default(),
            games: GameRules::default(),
            show_cursor: true,
            show_notice: true,
            play_sound: true,
            folder: None,
            memory_mb: 512,
            paused: false,
            player_volume: 0.8,
        }
    }
}

impl Settings {
    /// Missing or damaged settings fall back to the defaults.
    pub fn load(root: &Path) -> Self {
        let mut settings: Self = storage::read_json(&root.join(SETTINGS_FILE)).unwrap_or_default();
        settings.repair();
        settings
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        storage::write_json(&root.join(SETTINGS_FILE), self)
    }

    fn repair(&mut self) {
        if self.clips.is_empty() {
            self.clips = Self::default().clips;
        }
        self.clips.iter_mut().for_each(|c| c.seconds = c.seconds.clamp(1, LONGEST));
        self.quality.fps = self.quality.fps.clamp(10, 240);
        self.quality.bitrate_mbps = self.quality.bitrate_mbps.clamp(*BITRATES.start(), *BITRATES.end());
        self.memory_mb = self.memory_mb.max(64);
    }

    /// How much has to be remembered to satisfy every key.
    pub fn buffer_seconds(&self) -> u32 {
        self.clips.iter().map(|c| c.seconds).max().unwrap_or(30)
    }
}

/// `90` -> `1 min 30 s`.
pub fn length_label(seconds: u32) -> String {
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_never_grow() {
        let quality = |height| Quality { height, ..Quality::default() };
        assert_eq!(quality(Some(1080)).output_size((2560, 1440)), (1920, 1080));
        assert_eq!(quality(Some(1080)).output_size((1280, 720)), (1280, 720));
        assert_eq!(quality(None).output_size((1367, 769)), (1366, 768));
        assert_eq!(quality(Some(480)).output_size((3440, 1440)), (1146, 480));
    }

    #[test]
    fn recommended_bitrates_are_sensible() {
        let native = (3840, 2160);
        let bitrate = |height, fps, codec| Quality { height: Some(height), fps, bitrate_mbps: 0, codec }.recommended_bitrate(native);
        assert_eq!(bitrate(1080, 60, Codec::H264), 20);
        assert!((8..=12).contains(&bitrate(720, 60, Codec::H264)));
        assert!((28..=36).contains(&bitrate(1440, 60, Codec::H264)));
        assert!((3..=5).contains(&bitrate(480, 30, Codec::H264)));
        assert!(bitrate(1080, 60, Codec::Av1) < bitrate(1080, 60, Codec::H264));
    }

    #[test]
    fn presets_are_recognised_until_something_changes() {
        let native = (2560, 1440);
        let mut quality = Preset::High.quality(Codec::Hevc, native);
        assert_eq!(quality.preset(native), Some(Preset::High));
        quality.bitrate_mbps += 5;
        assert_eq!(quality.preset(native), None);
    }

    #[test]
    fn old_or_broken_files_still_load() {
        let mut settings: Settings = serde_json::from_str(r#"{"clips":[],"quality":{"fps":0}}"#).unwrap();
        settings.repair();
        assert_eq!((settings.clips.len(), settings.quality.fps), (2, 10));
        let saved = serde_json::to_string(&Settings::default()).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), Settings::default());
    }

    #[test]
    fn keys_are_readable() {
        assert_eq!(Hotkey { alt: true, ..Hotkey::function(9) }.label(), "Alt + F9");
        assert_eq!(length_label(90), "1 min 30 s");
    }
}
