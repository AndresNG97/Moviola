//! The last minutes of the game, always ready to become a clip.
//!
//! Everything is kept already compressed, in segments that start with a key picture. The newest live in
//! memory; when they take more than allowed, the oldest move to disk, so half an hour costs no more memory
//! than half a minute.

use std::{
    borrow::Cow,
    collections::VecDeque,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};

use crate::media::{Packet, Track, VIDEO_RATE};

const SPILL_FILE_SIZE: u64 = 64 << 20;
/// In video ticks: more than it ever takes.
const SOUND_DELAY: i64 = VIDEO_RATE as i64;

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub track: Track,
    pub time: i64,
    pub key: bool,
    pub size: u32,
}

/// Pictures from one key picture to the next, and the sound that arrived meanwhile.
#[derive(Debug)]
pub struct Segment {
    /// In video ticks.
    pub start: i64,
    pub end: i64,
    pub entries: Vec<Entry>,
    pub size: usize,
    body: Body,
}

#[derive(Debug)]
enum Body {
    Memory(Vec<u8>),
    Disk { file: Arc<SpillFile>, offset: u64 },
}

impl Segment {
    pub fn read(&self) -> Result<Cow<'_, [u8]>> {
        match &self.body {
            Body::Memory(bytes) => Ok(Cow::Borrowed(bytes)),
            Body::Disk { file, offset } => file.read(*offset, self.size).map(Cow::Owned),
        }
    }

    fn in_memory(&self) -> bool {
        matches!(self.body, Body::Memory(_))
    }
}

#[derive(Default)]
struct Open {
    start: i64,
    last: i64,
    entries: Vec<Entry>,
    bytes: Vec<u8>,
}

impl Open {
    fn seal(self, end: i64) -> Arc<Segment> {
        let mut bytes = self.bytes;
        bytes.shrink_to_fit();
        Arc::new(Segment { start: self.start, end, entries: self.entries, size: bytes.len(), body: Body::Memory(bytes) })
    }
}

pub struct ReplayBuffer {
    /// In video ticks.
    keep: i64,
    /// Used for the length of the very last picture.
    frame: i64,
    sealed: VecDeque<Arc<Segment>>,
    open: Option<Open>,
}

impl ReplayBuffer {
    pub fn new(keep: i64, frame: i64) -> Self {
        Self { keep, frame, sealed: VecDeque::new(), open: None }
    }

    pub fn set_length(&mut self, keep: i64) {
        self.keep = keep;
        self.forget();
    }

    /// Returns the segment that this packet completes, if any.
    pub fn push(&mut self, packet: Packet) -> Option<Arc<Segment>> {
        let mut completed = None;
        if packet.track == Track::Video {
            if packet.key {
                let size = self.sealed.back().map_or(0, |s| s.size);
                let next = Open { start: packet.time, last: packet.time, bytes: Vec::with_capacity(size), ..Default::default() };
                completed = self.open.replace(next).map(|open| open.seal(packet.time));
            }
            if let Some(open) = &mut self.open {
                open.last = packet.time;
            }
        }
        // Nothing can be decoded before the first key picture.
        if let Some(open) = &mut self.open {
            open.entries.push(Entry { track: packet.track, time: packet.time, key: packet.key, size: packet.data.len() as u32 });
            open.bytes.extend(&packet.data);
        }
        if let Some(segment) = &completed {
            self.sealed.push_back(segment.clone());
            self.forget();
        }
        completed
    }

    /// Shows the picture before the last one again at `time`, without compressing anything. Only when both are
    /// alone in their segments, so that they need no other, and nothing after `last` is still on its way.
    /// The caller knows that they look the same.
    pub fn repeated(&self, last: i64, time: i64) -> Option<Packet> {
        let alone = |entries: &[Entry]| entries.iter().filter(|e| e.track == Track::Video).count() == 1;
        let open = self.open.as_ref().filter(|o| o.last == last && alone(&o.entries))?;
        let previous = self.sealed.back().filter(|s| s.end == open.start && alone(&s.entries))?;
        // Segments start with their key picture.
        let data = previous.read().ok()?[..previous.entries[0].size as usize].to_vec();
        Some(Packet { track: Track::Video, time, key: true, data })
    }

    fn forget(&mut self) {
        while self.sealed.len() > 1 && self.now() - self.sealed[1].start >= self.keep {
            self.sealed.pop_front();
        }
    }

    fn now(&self) -> i64 {
        self.open.as_ref().map(|o| o.last + self.frame).or(self.sealed.back().map(|s| s.end)).unwrap_or(0)
    }

    /// Ticks that a clip could have right now.
    pub fn available(&self) -> i64 {
        let start = self.sealed.front().map(|s| s.start).or(self.open.as_ref().map(|o| o.start));
        start.map_or(0, |start| (self.now() - start).min(self.keep))
    }

    /// What has been captured since the last key picture, as if it were complete.
    pub fn unfinished(&self) -> Option<Arc<Segment>> {
        self.open.as_ref().map(|open| {
            let copy = Open { start: open.start, last: open.last, entries: open.entries.clone(), bytes: open.bytes.clone() };
            copy.seal(open.last + self.frame)
        })
    }

    /// The segments that hold the last `length` ticks before `until`. Sound arrives later than the
    /// pictures it goes with, so what follows `until` for a moment is included too.
    pub fn last(&self, length: i64, until: i64) -> Vec<Arc<Segment>> {
        let limit = until.saturating_add(SOUND_DELAY);
        let mut chosen: Vec<_> = self.sealed.iter().cloned().chain(self.unfinished()).filter(|s| s.start < limit).collect();
        let end = self.now().min(until);
        let first = chosen.iter().rposition(|s| s.start <= end - length).unwrap_or(0);
        chosen.drain(..first);
        chosen
    }

    pub fn memory(&self) -> usize {
        let sealed: usize = self.sealed.iter().filter(|s| s.in_memory()).map(|s| s.size).sum();
        sealed + self.open.as_ref().map_or(0, |o| o.bytes.capacity())
    }

    fn oldest_in_memory(&self) -> Option<Arc<Segment>> {
        self.sealed.iter().find(|s| s.in_memory()).cloned()
    }

    fn replace(&mut self, old: &Arc<Segment>, new: Segment) {
        // It may have been forgotten in the meantime.
        if let Some(slot) = self.sealed.iter_mut().find(|s| Arc::ptr_eq(s, old)) {
            *slot = Arc::new(new);
        }
    }
}

/// Moves segments out of memory. Runs on its own thread, so a slow disk never delays the capture.
pub struct Spiller {
    folder: PathBuf,
    limit: usize,
    current: Option<(Arc<SpillFile>, u64)>,
    count: u32,
}

impl Spiller {
    /// `folder` is only for this: whatever a previous run left there is deleted.
    pub fn new(folder: PathBuf, limit: usize) -> Self {
        if let Ok(entries) = fs::read_dir(&folder) {
            for entry in entries.flatten().filter(|e| e.path().extension().is_some_and(|x| x == SPILL_EXTENSION)) {
                let _ = fs::remove_file(entry.path());
            }
        }
        Self { folder, limit, current: None, count: 0 }
    }

    pub fn relieve(&mut self, buffer: &Mutex<ReplayBuffer>) -> Result<()> {
        loop {
            let segment = {
                let buffer = buffer.lock().unwrap();
                if buffer.memory() <= self.limit {
                    return Ok(());
                }
                match buffer.oldest_in_memory() {
                    Some(segment) => segment,
                    None => return Ok(()),
                }
            };
            let (file, offset) = self.store(&segment.read()?)?;
            let moved = Segment {
                start: segment.start,
                end: segment.end,
                entries: segment.entries.clone(),
                size: segment.size,
                body: Body::Disk { file, offset },
            };
            buffer.lock().unwrap().replace(&segment, moved);
        }
    }

    fn store(&mut self, bytes: &[u8]) -> Result<(Arc<SpillFile>, u64)> {
        let (file, used) = match self.current.take().filter(|(_, used)| *used < SPILL_FILE_SIZE) {
            Some(current) => current,
            None => {
                self.count += 1;
                (Arc::new(SpillFile::create(&self.folder, self.count)?), 0)
            }
        };
        file.write(used, bytes)?;
        self.current = Some((file.clone(), used + bytes.len() as u64));
        Ok((file, used))
    }
}

const SPILL_EXTENSION: &str = "replay";

/// Deletes itself when the last segment inside is forgotten.
#[derive(Debug)]
struct SpillFile {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl SpillFile {
    fn create(folder: &std::path::Path, number: u32) -> Result<Self> {
        fs::create_dir_all(folder)?;
        let path = folder.join(format!("{number:06}.{SPILL_EXTENSION}"));
        let file = File::options().create(true).truncate(true).read(true).write(true).open(&path);
        let file = file.with_context(|| format!("No se pudo crear {}", path.display()))?;
        Ok(Self { path, file: Mutex::new(Some(file)) })
    }

    fn with<T>(&self, offset: u64, work: impl FnOnce(&mut File) -> std::io::Result<T>) -> Result<T> {
        let mut file = self.file.lock().unwrap();
        let file = file.as_mut().context("El búfer del disco ya no existe")?;
        file.seek(SeekFrom::Start(offset))?;
        work(file).context("Falló el búfer del disco")
    }

    fn write(&self, offset: u64, bytes: &[u8]) -> Result<()> {
        self.with(offset, |file| file.write_all(bytes))
    }

    fn read(&self, offset: u64, size: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![0; size];
        self.with(offset, |file| file.read_exact(&mut bytes))?;
        Ok(bytes)
    }
}

impl Drop for SpillFile {
    fn drop(&mut self) {
        self.file.lock().unwrap().take();
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = VIDEO_RATE as i64;

    /// One picture every half second, a key one every second, each made of its own number.
    fn fill(buffer: &mut ReplayBuffer, halves: std::ops::Range<i64>) {
        for n in halves {
            let time = n * SECOND / 2;
            buffer.push(Packet { track: Track::Video, time, key: n % 2 == 0, data: vec![n as u8; 100] });
        }
    }

    #[test]
    fn keeps_enough_and_no_more() {
        let mut buffer = ReplayBuffer::new(5 * SECOND, SECOND / 2);
        fill(&mut buffer, 0..40);
        assert_eq!(buffer.available(), 5 * SECOND);
        assert!(buffer.sealed.len() <= 6);
        let clip = buffer.last(5 * SECOND, i64::MAX);
        let length = clip.last().unwrap().end - clip[0].start;
        assert!((5 * SECOND..6 * SECOND).contains(&length), "{length}");
    }

    #[test]
    fn a_short_clip_out_of_a_long_buffer() {
        let mut buffer = ReplayBuffer::new(30 * SECOND, SECOND / 2);
        fill(&mut buffer, 0..41);
        let clip = buffer.last(3 * SECOND, i64::MAX);
        assert_eq!(clip[0].start, 17 * SECOND);
        // Asked for a moment that has already passed.
        let clip = buffer.last(3 * SECOND, 10 * SECOND);
        assert_eq!((clip[0].start, clip.last().unwrap().end), (7 * SECOND, 11 * SECOND));
    }

    #[test]
    fn a_still_picture_is_repeated_by_turns() {
        let mut buffer = ReplayBuffer::new(5 * SECOND, SECOND / 60);
        let video = |time, key, data| Packet { track: Track::Video, time, key, data: vec![data; 10] };
        buffer.push(video(0, true, 1));
        buffer.push(video(10, false, 2));
        buffer.push(video(SECOND, true, 3));
        // The one before is made of several pictures.
        assert!(buffer.repeated(SECOND, 2 * SECOND).is_none());
        buffer.push(video(2 * SECOND, true, 4));
        buffer.push(Packet { track: Track::Audio, time: 0, key: true, data: vec![9; 5] });
        // Something sent later has not come out yet.
        assert!(buffer.repeated(3 * SECOND, 4 * SECOND).is_none());
        for (n, expected) in [(3, 3), (4, 4), (5, 3)] {
            let packet = buffer.repeated((n - 1) * SECOND, n * SECOND).unwrap();
            assert_eq!((packet.time, packet.key, &packet.data), (n * SECOND, true, &vec![expected; 10]));
            buffer.push(packet);
        }
    }

    #[test]
    fn nothing_is_kept_before_the_first_key_picture() {
        let mut buffer = ReplayBuffer::new(5 * SECOND, SECOND / 2);
        fill(&mut buffer, 1..2);
        assert_eq!((buffer.available(), buffer.last(SECOND, i64::MAX).len()), (0, 0));
    }

    #[test]
    fn old_segments_move_to_disk_and_are_deleted_with_it() {
        let folder = std::env::temp_dir().join(format!("moviola-spill-{}", std::process::id()));
        let buffer = Mutex::new(ReplayBuffer::new(20 * SECOND, SECOND / 2));
        fill(&mut buffer.lock().unwrap(), 0..40);
        let mut spiller = Spiller::new(folder.clone(), 900);
        spiller.relieve(&buffer).unwrap();
        assert!(buffer.lock().unwrap().memory() <= 900);
        let clip = buffer.lock().unwrap().last(20 * SECOND, i64::MAX);
        let numbers: Vec<u8> = clip.iter().flat_map(|s| s.read().unwrap().chunks(100).map(|c| c[0]).collect::<Vec<_>>()).collect();
        assert_eq!(numbers, (0..40).collect::<Vec<u8>>());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        drop((clip, buffer, spiller));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir(&folder).unwrap();
    }
}
