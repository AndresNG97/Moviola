//! Joins sounds that arrive with their own clocks into one continuous track.

use std::collections::VecDeque;

use crate::media::AUDIO_BLOCK;

pub type Frame = [f32; 2];

/// Differences this small are noise in the timestamps.
const TOLERANCE: i64 = 240;
/// Clocks that drift apart are brought back one sample at a time, which cannot be heard.
/// Anything larger is a real gap.
const GAP: i64 = 1920;
/// Nothing plausible is ever this far ahead.
const SOURCE_LIMIT: usize = 48_000 * 10;

struct Source {
    gain: f32,
    /// Instant of the first queued frame.
    head: i64,
    queue: VecDeque<Frame>,
}

pub struct Mixer {
    sources: Vec<Source>,
    next: i64,
}

impl Mixer {
    /// `start` is the instant of the first frame that will come out.
    pub fn new(gains: &[f32], start: i64) -> Self {
        let sources = gains.iter().map(|gain| Source { gain: *gain, head: start, queue: VecDeque::new() }).collect();
        Self { sources, next: start }
    }

    pub fn push(&mut self, source: usize, at: i64, frames: &[Frame]) {
        let source = &mut self.sources[source];
        let mut frames = frames;
        if source.queue.is_empty() {
            source.head = source.head.max(self.next);
        }
        let end = source.head + source.queue.len() as i64;
        let off = at - end;
        if off > GAP {
            let silence = (off as usize).min(SOURCE_LIMIT);
            source.queue.extend(std::iter::repeat_n([0.0; 2], silence));
        } else if off < -GAP {
            // Already covered: only what is new counts.
            frames = &frames[(-off as usize).min(frames.len())..];
        } else if off > TOLERANCE {
            source.queue.extend(frames.first());
        } else if off < -TOLERANCE {
            frames = frames.get(1..).unwrap_or_default();
        }
        source.queue.extend(frames);
    }

    /// The next block, if it ends before `until`. Sources without sound there are silent.
    pub fn pull(&mut self, until: i64) -> Option<(i64, [Frame; AUDIO_BLOCK])> {
        if self.next + AUDIO_BLOCK as i64 > until {
            return None;
        }
        let at = self.next;
        let mut block = [[0.0; 2]; AUDIO_BLOCK];
        for source in &mut self.sources {
            let late = ((at - source.head).max(0) as usize).min(source.queue.len());
            source.queue.drain(..late);
            source.head += late as i64;
            let from = (source.head - at).clamp(0, AUDIO_BLOCK as i64) as usize;
            let count = (AUDIO_BLOCK - from).min(source.queue.len());
            for (output, input) in block[from..].iter_mut().zip(source.queue.drain(..count)) {
                output[0] += input[0] * source.gain;
                output[1] += input[1] * source.gain;
            }
            source.head += count as i64;
        }
        block.iter_mut().flatten().for_each(|v| *v = soften(*v));
        self.next += AUDIO_BLOCK as i64;
        Some((at, block))
    }
}

/// Leaves normal levels alone and bends the peaks instead of cutting them.
fn soften(value: f32) -> f32 {
    const KNEE: f32 = 0.9;
    let level = value.abs();
    if level <= KNEE {
        return value;
    }
    let over = (level - KNEE) / (1.0 - KNEE);
    (KNEE + (1.0 - KNEE) * over / (1.0 + over)).copysign(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_fills_what_nobody_plays() {
        let mut mixer = Mixer::new(&[1.0], 0);
        mixer.push(0, 3000, &[[0.5; 2]; 480]);
        assert!(mixer.pull(1023).is_none());
        let heard: Vec<Frame> = (0..4).flat_map(|_| mixer.pull(100_000).unwrap().1).collect();
        assert!(heard[..3000].iter().all(|f| f[0] == 0.0));
        assert!(heard[3000..3480].iter().all(|f| f[0] == 0.5));
        assert!(heard[3480..].iter().all(|f| f[0] == 0.0));
    }

    #[test]
    fn sources_add_up_without_clipping() {
        let mut mixer = Mixer::new(&[1.0, 0.5], 0);
        mixer.push(0, 0, &[[0.4; 2]; 1024]);
        mixer.push(1, 0, &[[0.4; 2]; 1024]);
        assert!((mixer.pull(1024).unwrap().1[500][0] - 0.6).abs() < 1e-6);
        mixer.push(0, 1024, &[[1.0; 2]; 1024]);
        mixer.push(1, 1024, &[[1.0; 2]; 1024]);
        let loud = mixer.pull(2048).unwrap().1[500][0];
        assert!((0.95..1.0).contains(&loud));
    }

    #[test]
    fn a_drifting_clock_never_leaves_holes() {
        let mut mixer = Mixer::new(&[1.0], 0);
        let mut blocks = 0;
        // This device plays 0.1 % slow, far worse than a real one.
        for n in 0..20_000i64 {
            mixer.push(0, n * 480 + n * 480 / 1000, &[[0.5; 2]; 480]);
            while let Some((at, block)) = mixer.pull(n * 480 - 4800) {
                assert!(block.iter().all(|f| f[0] == 0.5), "hole at {at}");
                blocks += 1;
            }
        }
        assert!(blocks > 9000);
    }

    #[test]
    fn sound_that_arrives_too_late_is_dropped() {
        let mut mixer = Mixer::new(&[1.0], 0);
        mixer.pull(1024).unwrap();
        mixer.pull(2048).unwrap();
        mixer.push(0, 0, &[[0.5; 2]; 2400]);
        let (at, block) = mixer.pull(4096).unwrap();
        assert_eq!(at, 2048);
        assert!(block[..352].iter().all(|f| f[0] == 0.5));
        assert!(block[352..].iter().all(|f| f[0] == 0.0));
    }
}
