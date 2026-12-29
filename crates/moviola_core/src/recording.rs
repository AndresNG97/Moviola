//! From segments to files: clips of what already happened and recordings of what is happening.

use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};

use crate::{
    media::{AUDIO_BLOCK, Track, video_to_audio},
    mp4::{self, Sample, TrackFormat, TrackTable},
    replay::Segment,
};

const VIDEO: usize = 0;
const AUDIO: usize = 1;

/// Sorts the contents of consecutive segments into the tracks of a file.
struct Assembler {
    tables: Vec<TrackTable>,
    /// Where the file starts, in video ticks.
    start: Option<i64>,
    /// Bytes laid out so far.
    position: u64,
}

/// What one segment adds to the file, in order.
struct Piece {
    video: Vec<Sample>,
    audio: Vec<Sample>,
    /// Parts of the segment: first the pictures, then the sound.
    ranges: Vec<std::ops::Range<usize>>,
}

impl Piece {
    fn write(&self, body: &[u8], output: &mut dyn Write) -> Result<()> {
        for range in &self.ranges {
            output.write_all(&body[range.clone()])?;
        }
        Ok(())
    }

    fn size(&self) -> u64 {
        self.ranges.iter().map(|r| r.len() as u64).sum()
    }
}

impl Assembler {
    /// The video format comes first; the audio one is optional.
    fn new(formats: &[TrackFormat]) -> Self {
        Self { tables: formats.iter().cloned().map(TrackTable::new).collect(), start: None, position: 0 }
    }

    /// `until` is in video ticks; what comes later is left out.
    fn add(&mut self, segment: &Segment, until: i64) -> Piece {
        let start = *self.start.get_or_insert(segment.start);
        let mut pictures = Vec::new();
        let mut sounds = Vec::new();
        let mut at = 0;
        for entry in &segment.entries {
            let range = at..at + entry.size as usize;
            at = range.end;
            match entry.track {
                Track::Video if entry.time < until => pictures.push((entry, range)),
                Track::Audio if self.tables.len() > AUDIO && entry.time < video_to_audio(until) => sounds.push((entry, range)),
                _ => {}
            }
        }
        let end = segment.end.min(until);
        let next = pictures.iter().skip(1).map(|(e, _)| e.time).chain([end]);
        let video: Vec<Sample> = pictures
            .iter()
            .zip(next)
            .map(|((e, _), next)| Sample { duration: (next - e.time).max(1) as u32, size: e.size, key: e.key })
            .collect();

        let mut audio = Vec::with_capacity(sounds.len());
        let beginning = video_to_audio(start);
        sounds.retain(|(entry, _)| {
            let table = &mut self.tables[AUDIO];
            // The first block usually starts a little before the first picture.
            let useful = !table.samples.is_empty() || !audio.is_empty() || entry.time + AUDIO_BLOCK as i64 > beginning;
            if useful {
                if table.samples.is_empty() && audio.is_empty() {
                    table.skip = (beginning - entry.time).max(0) as u64;
                }
                audio.push(Sample { duration: AUDIO_BLOCK as u32, size: entry.size, key: true });
            }
            useful
        });

        let ranges = pictures.into_iter().chain(sounds).map(|(_, range)| range).collect();
        let piece = Piece { video, audio, ranges };
        let pictures_size: u64 = piece.video.iter().map(|s| s.size as u64).sum();
        self.tables[VIDEO].push(self.position, &piece.video);
        if let Some(table) = self.tables.get_mut(AUDIO) {
            table.push(self.position + pictures_size, &piece.audio);
        }
        self.position += piece.size();
        piece
    }
}

/// Writes consecutive segments as a finished clip, leaving out what comes after `until`.
pub fn save_clip(path: &Path, formats: &[TrackFormat], segments: &[Arc<Segment>], until: i64) -> Result<()> {
    ensure!(!segments.is_empty(), "Todavía no hay nada grabado");
    let mut assembler = Assembler::new(formats);
    let pieces: Vec<Piece> = segments.iter().map(|s| assembler.add(s, until)).collect();
    mp4::write(path, &assembler.tables, |file| {
        for (segment, piece) in segments.iter().zip(&pieces) {
            piece.write(&segment.read()?, file)?;
        }
        Ok(())
    })
}

/// A file that grows while the game is played. If the computer goes down it can still be opened;
/// when it ends well it becomes an ordinary MP4 without copying anything.
pub struct Recording {
    path: PathBuf,
    file: File,
    assembler: Assembler,
    /// Where the media starts, right after the room for its header.
    media: u64,
    end: u64,
    count: u32,
}

const PLACEHOLDER: [u8; 16] = [0, 0, 0, 16, b'f', b'r', b'e', b'e', 0, 0, 0, 0, 0, 0, 0, 0];

impl Recording {
    pub fn create(path: &Path, formats: &[TrackFormat]) -> Result<Self> {
        let mut file = File::create(path).with_context(|| format!("No se pudo crear {}", path.display()))?;
        let kind = mp4::file_type();
        let index = mp4::growing_index(formats);
        file.write_all(&kind)?;
        file.write_all(&PLACEHOLDER)?;
        file.write_all(&index)?;
        let media = kind.len() as u64;
        let end = media + (PLACEHOLDER.len() + index.len()) as u64;
        Ok(Self { path: path.into(), file, assembler: Assembler::new(formats), media, end, count: 0 })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn add(&mut self, segment: &Segment) -> Result<()> {
        let times: Vec<u64> = self.assembler.tables.iter().map(TrackTable::stored).collect();
        // Offsets of this kind of file count from its beginning.
        let before = self.assembler.position;
        self.assembler.position = 0;
        let piece = self.assembler.add(segment, i64::MAX);
        self.assembler.position = before + piece.size();

        let mut parts: Vec<(usize, u64, &[Sample])> = Vec::new();
        for (track, samples) in [(VIDEO, &piece.video), (AUDIO, &piece.audio)] {
            if !samples.is_empty() {
                parts.push((track, times[track], samples));
            }
        }
        self.count += 1;
        let head = mp4::fragment(self.count, &parts);
        let base = self.end + head.len() as u64 + 8;
        for (track, _, _) in &parts {
            self.assembler.tables[*track].chunks.last_mut().unwrap().offset += base;
        }
        let mut whole = head;
        whole.extend((piece.size() as u32 + 8).to_be_bytes());
        whole.extend(b"mdat");
        piece.write(&segment.read()?, &mut whole)?;
        self.file.write_all(&whole).with_context(|| format!("No se pudo escribir en {}", self.path.display()))?;
        self.end += whole.len() as u64;
        Ok(())
    }

    /// Adds the definitive index and hides the provisional structure behind a single block of media.
    pub fn finish(mut self) -> Result<PathBuf> {
        ensure!(self.count > 0, "La grabación está vacía");
        self.file.write_all(&mp4::index(&self.assembler.tables, 0))?;
        self.file.sync_data()?;
        self.file.seek(SeekFrom::Start(self.media))?;
        self.file.write_all(&mp4::media_header(self.end - self.media))?;
        Ok(self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        media::{Packet, VIDEO_RATE},
        mp4::Movie,
        replay::ReplayBuffer,
    };

    const SECOND: i64 = VIDEO_RATE as i64;

    fn formats() -> Vec<TrackFormat> {
        vec![TrackFormat::video(640, 360, mp4::boxed(b"avc1", &[0; 78])), TrackFormat::audio(mp4::boxed(b"mp4a", &[0; 28]))]
    }

    /// Four pictures per second and a key one every second, with sound that arrives a little late.
    fn capture(seconds: i64) -> (ReplayBuffer, Vec<Arc<Segment>>) {
        let mut buffer = ReplayBuffer::new(60 * SECOND, SECOND / 4);
        let mut sealed = Vec::new();
        let mut sound = 0;
        for n in 0..seconds * 4 {
            let time = n * SECOND / 4;
            sealed.extend(buffer.push(Packet { track: Track::Video, time, key: n % 4 == 0, data: vec![n as u8; 10] }));
            while (sound + 1) * 1024 + 4800 < video_to_audio(time) {
                buffer.push(Packet { track: Track::Audio, time: sound * 1024, key: true, data: vec![200; 3] });
                sound += 1;
            }
        }
        (buffer, sealed)
    }

    fn first_bytes(path: &Path, table: &TrackTable) -> Vec<u8> {
        let bytes = std::fs::read(path).unwrap();
        table.chunks.iter().map(|c| bytes[c.offset as usize]).collect()
    }

    #[test]
    fn a_clip_starts_with_picture_and_sound_together() {
        let path = std::env::temp_dir().join(format!("moviola-clip-{}.mp4", std::process::id()));
        let (buffer, _) = capture(10);
        let until = 9 * SECOND;
        save_clip(&path, &formats(), &buffer.last(4 * SECOND, until), until).unwrap();
        let movie = Movie::open(&path).unwrap();
        assert_eq!(movie.seconds(), 4.0);
        let [video, audio] = &movie.tracks[..] else { panic!() };
        assert_eq!(first_bytes(&path, video), [20, 24, 28, 32]);
        assert!(first_bytes(&path, audio).iter().all(|b| *b == 200));
        // Block 234 covers the instant 5 s: it starts at 239616 and the picture at 240000.
        assert_eq!(audio.skip, 384);
        assert!((audio.length() as f64 / 48_000.0 - 4.0).abs() < 0.1, "{}", audio.length());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_recording_becomes_an_ordinary_file() {
        let path = std::env::temp_dir().join(format!("moviola-recording-{}.mp4", std::process::id()));
        let (_, segments) = capture(6);
        let mut recording = Recording::create(&path, &formats()).unwrap();
        segments.iter().skip(1).for_each(|s| recording.add(s).unwrap());
        recording.finish().unwrap();
        let movie = Movie::open(&path).unwrap();
        assert_eq!(movie.seconds(), 4.0);
        assert_eq!(first_bytes(&path, &movie.tracks[0]), [4, 8, 12, 16]);
        assert!(first_bytes(&path, &movie.tracks[1]).iter().all(|b| *b == 200));
        std::fs::remove_file(&path).unwrap();
    }
}
