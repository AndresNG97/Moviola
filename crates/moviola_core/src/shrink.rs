//! Chooses the best picture that fits in a given file size.

use crate::settings::Audio;

pub const SIZES_MB: [u32; 4] = [10, 25, 50, 100];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub video_bitrate: u32,
    pub audio_bitrate: u32,
}

/// Bits per pixel under which H.264 starts to fall apart in a game.
const CLEAN: f64 = 0.06;
/// Room for the index and for encoders that overshoot.
const MARGIN: f64 = 0.93;
const LOWEST_BITRATE: f64 = 150_000.0;

pub fn plan(source: (u32, u32), fps: f64, seconds: f64, megabytes: u32) -> Plan {
    let total = megabytes as f64 * 1e6 * 8.0 * MARGIN / seconds.max(0.1);
    let audio_bitrate = if total < 1_500_000.0 { 96_000 } else { Audio::BITRATE };
    // More than this is wasted.
    let video = (total - audio_bitrate as f64).clamp(LOWEST_BITRATE, 60_000_000.0);
    let smooth = (fps.round() as u32).clamp(10, 60);
    let calm = smooth.min(30);
    // Smoothness is worth more than sharpness in a game, up to a point.
    let options = [(1440, smooth), (1080, smooth), (720, smooth), (720, calm), (480, calm), (360, calm)];
    let size = |height: u32| {
        let height = height.min(source.1);
        ((source.0 as u64 * height as u64 / source.1.max(1) as u64) as u32 & !1, height & !1)
    };
    let fits = |(height, fps): &(u32, u32)| {
        let (width, height) = size(*height);
        video / (width as f64 * height as f64 * *fps as f64) >= CLEAN
    };
    let (height, fps) = options.into_iter().find(fits).unwrap_or((360, calm));
    let (width, height) = size(height);
    Plan { width, height, fps, video_bitrate: video as u32, audio_bitrate }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_clips_look_better_in_the_same_space() {
        let of = |seconds| plan((2560, 1440), 60.0, seconds, 10);
        assert_eq!((of(5.0).height, of(5.0).fps), (1440, 60));
        assert_eq!((of(15.0).height, of(15.0).fps), (720, 60));
        assert_eq!((of(30.0).height, of(30.0).fps), (720, 30));
        assert_eq!(of(300.0).height, 360);
    }

    #[test]
    fn the_result_fits_and_never_grows() {
        for seconds in [3.0, 30.0, 120.0] {
            let plan = plan((1280, 720), 30.0, seconds, 25);
            assert!(plan.height <= 720 && plan.fps == 30);
            assert!((plan.video_bitrate + plan.audio_bitrate) as f64 * seconds / 8.0 < 25e6);
        }
    }
}
