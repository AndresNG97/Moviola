//! Cuts a clip without touching its quality: the wanted pictures are copied as they are.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use anyhow::{Result, ensure};

use crate::mp4::{self, Movie, TrackTable};

/// Seconds of each track stored together.
const SLICE: f64 = 1.0;

/// The end is exact. The beginning moves back to the nearest instant of `starts`: hiding the pictures before
/// a later one is allowed by the format, but Windows then plays sound and picture out of step.
pub fn trim(source: &Path, target: &Path, from: f64, to: f64) -> Result<()> {
    let movie = Movie::open(source)?;
    // A little over, in case the instant was rounded.
    let from = starts(&movie).into_iter().rfind(|s| *s <= from + 0.002).unwrap_or(0.0);
    let to = to.min(movie.seconds());
    ensure!(to - from > 0.01, "El recorte está vacío");
    let cuts: Vec<Cut> = movie.tracks.iter().map(|t| Cut::new(t, from, to)).collect::<Result<_>>()?;

    let mut tables: Vec<TrackTable> = cuts.iter().map(|c| c.table.clone()).collect();
    let mut parts: Vec<(u64, u64)> = Vec::new();
    let mut position = 0;
    let mut next = vec![0; cuts.len()];
    let mut limit = SLICE;
    while cuts.iter().zip(&next).any(|(c, n)| *n < c.pieces.len()) {
        for (index, cut) in cuts.iter().enumerate() {
            let first = next[index];
            let last = first + cut.pieces[first..].iter().take_while(|p| p.time < limit).count();
            let samples: Vec<_> = cut.pieces[first..last].iter().map(|p| p.sample).collect();
            tables[index].push(position, &samples);
            for piece in &cut.pieces[first..last] {
                let size = piece.sample.size as u64;
                match parts.last_mut() {
                    Some((start, length)) if *start + *length == piece.offset => *length += size,
                    _ => parts.push((piece.offset, size)),
                }
                position += size;
            }
            next[index] = last;
        }
        limit += SLICE;
    }

    let mut input = File::open(source)?;
    mp4::write(target, &tables, |output| {
        for (offset, length) in &parts {
            input.seek(SeekFrom::Start(*offset))?;
            copy(&mut input, output, *length)?;
        }
        Ok(())
    })
}

fn copy(input: &mut File, output: &mut dyn Write, length: u64) -> Result<()> {
    let copied = std::io::copy(&mut input.take(length), output)?;
    ensure!(copied == length, "El vídeo original está incompleto");
    Ok(())
}

struct Cut {
    table: TrackTable,
    pieces: Vec<Piece>,
}

struct Piece {
    sample: mp4::Sample,
    offset: u64,
    /// Seconds from the first piece.
    time: f64,
}

impl Cut {
    fn new(track: &TrackTable, from: f64, to: f64) -> Result<Self> {
        let rate = track.format.rate as f64;
        let start = track.skip + (from * rate).round() as u64;
        let end = track.skip + (to * rate).round() as u64;

        let mut offsets = Vec::with_capacity(track.samples.len());
        let mut samples = track.samples.iter();
        for chunk in &track.chunks {
            let mut at = chunk.offset;
            for sample in samples.by_ref().take(chunk.samples as usize) {
                offsets.push(at);
                at += sample.size as u64;
            }
        }

        let mut times = Vec::with_capacity(track.samples.len());
        let mut at = 0;
        for sample in &track.samples {
            times.push(at);
            at += sample.duration as u64;
        }
        let shown = times.partition_point(|t| *t <= start).saturating_sub(1);
        let first = (0..=shown).rev().find(|i| track.samples.get(*i).is_some_and(|s| s.key));
        let last = times.partition_point(|t| *t < end);

        let mut table = TrackTable::new(track.format.clone());
        // The sound may end a little before the picture.
        let Some(first) = first.filter(|f| *f < last) else {
            ensure!(!track.is_video(), "El recorte está vacío");
            return Ok(Self { table, pieces: Vec::new() });
        };
        table.skip = start - times[first];
        table.shown = Some(end - start);
        let pieces = (first..last)
            .map(|i| Piece { sample: track.samples[i], offset: offsets[i], time: (times[i] - times[first]) as f64 / rate })
            .collect();
        Ok(Self { table, pieces })
    }
}

/// Seconds at which a cut can begin.
pub fn starts(movie: &Movie) -> Vec<f64> {
    let Some(video) = movie.video() else { return Vec::new() };
    let mut at = 0u64;
    let mut list = Vec::new();
    for sample in &video.samples {
        if sample.key && at >= video.skip {
            list.push((at - video.skip) as f64 / video.format.rate as f64);
        }
        at += sample.duration as u64;
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp4::{Sample, TrackFormat, boxed};

    #[test]
    fn a_cut_starts_on_a_key_picture_and_can_be_cut_again() {
        let folder = std::env::temp_dir();
        let name = |n: u32| folder.join(format!("moviola-trim-{}-{n}.mp4", std::process::id()));
        // Ten pictures per second, a key one every second; each byte says which one it is.
        let mut video = TrackTable::new(TrackFormat::video(64, 64, boxed(b"avc1", &[0; 78])));
        let mut audio = TrackTable::new(TrackFormat::audio(boxed(b"mp4a", &[0; 28])));
        let mut bytes = Vec::new();
        for second in 0..10u32 {
            let pictures: Vec<Sample> = (0..10).map(|n| Sample { duration: 9000, size: 1, key: n == 0 }).collect();
            video.push(bytes.len() as u64, &pictures);
            bytes.extend((0..10).map(|n| (second * 10 + n) as u8));
            audio.push(bytes.len() as u64, &[Sample { duration: 48_000, size: 1, key: true }]);
            bytes.push(100 + second as u8);
        }
        mp4::write(&name(0), &[video, audio], |f| Ok(f.write_all(&bytes)?)).unwrap();

        trim(&name(0), &name(1), 2.55, 6.0).unwrap();
        trim(&name(1), &name(2), 1.0, 2.05).unwrap();
        for (number, first, count, seconds) in [(1, 20u8, 40, 4.0), (2, 30, 11, 1.05)] {
            let movie = Movie::open(&name(number)).unwrap();
            let bytes = std::fs::read(name(number)).unwrap();
            let video = movie.video().unwrap();
            assert_eq!(bytes[video.chunks[0].offset as usize], first);
            assert_eq!((video.samples.len(), video.skip), (count, 0));
            assert_eq!(bytes[movie.tracks[1].chunks[0].offset as usize], 100 + first / 10);
            assert_eq!(movie.tracks[1].skip, 0);
            // The last picture may be shown for a little longer.
            assert!((movie.seconds() - seconds).abs() < 0.1, "{}", movie.seconds());
            std::fs::remove_file(name(number)).unwrap();
        }
        std::fs::remove_file(name(0)).unwrap();
    }
}
