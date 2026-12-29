//! A small MP4 writer and reader: exactly what clips need, so that saving one is only copying bytes.

use std::{
    fs::File,
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};

use crate::media::{AUDIO_RATE, Codec, VIDEO_RATE};

/// Time units of the movie as a whole.
const MOVIE_RATE: u32 = 90_000;
const COPY_BLOCK: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Video { width: u32, height: u32 },
    Audio,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackFormat {
    pub kind: TrackKind,
    pub rate: u32,
    /// The complete box that tells players how to decode the track.
    pub entry: Vec<u8>,
}

impl TrackFormat {
    pub fn video(width: u32, height: u32, entry: Vec<u8>) -> Self {
        Self { kind: TrackKind::Video { width, height }, rate: VIDEO_RATE, entry }
    }

    pub fn audio(entry: Vec<u8>) -> Self {
        Self { kind: TrackKind::Audio, rate: AUDIO_RATE, entry }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub duration: u32,
    pub size: u32,
    pub key: bool,
}

/// Samples of one track stored together.
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub offset: u64,
    pub samples: u32,
}

#[derive(Clone, Debug)]
pub struct TrackTable {
    pub format: TrackFormat,
    pub samples: Vec<Sample>,
    pub chunks: Vec<Chunk>,
    /// Ticks at the beginning that are there only for the decoder and are never shown.
    pub skip: u64,
    /// Ticks to show after them; `None` is everything left.
    pub shown: Option<u64>,
}

impl TrackTable {
    pub fn new(format: TrackFormat) -> Self {
        Self { format, samples: Vec::new(), chunks: Vec::new(), skip: 0, shown: None }
    }

    pub fn push(&mut self, offset: u64, samples: &[Sample]) {
        if !samples.is_empty() {
            self.samples.extend(samples);
            self.chunks.push(Chunk { offset, samples: samples.len() as u32 });
        }
    }

    pub fn stored(&self) -> u64 {
        self.samples.iter().map(|s| s.duration as u64).sum()
    }

    pub fn length(&self) -> u64 {
        let left = self.stored().saturating_sub(self.skip);
        self.shown.map_or(left, |shown| shown.min(left))
    }

    pub fn is_video(&self) -> bool {
        matches!(self.format.kind, TrackKind::Video { .. })
    }
}

pub fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(body.len() + 8);
    output.extend((body.len() as u32 + 8).to_be_bytes());
    output.extend(name);
    output.extend(body);
    output
}

fn versioned(name: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut whole = Vec::with_capacity(body.len() + 4);
    whole.extend((((version as u32) << 24) | flags).to_be_bytes());
    whole.extend(body);
    boxed(name, &whole)
}

fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

pub fn file_type() -> Vec<u8> {
    boxed(b"ftyp", b"isom\0\0\x02\0isomiso2iso6mp41")
}

const MATRIX: [u8; 36] = {
    let mut m = [0; 36];
    m[1] = 1;
    m[17] = 1;
    m[32] = 0x40;
    m
};

fn scaled(ticks: u64, from: u32, to: u32) -> u64 {
    (ticks as u128 * to as u128 / from as u128) as u64
}

/// The index of the file. `base` is added to every chunk offset; it never changes the size of the result.
pub fn index(tables: &[TrackTable], base: u64) -> Vec<u8> {
    let length = tables.iter().map(|t| scaled(t.length(), t.format.rate, MOVIE_RATE)).max().unwrap_or(0);
    let mut body = movie_header(length, tables.len() as u32);
    for (number, table) in tables.iter().enumerate() {
        body.extend(track(table, number as u32 + 1, base));
    }
    boxed(b"moov", &body)
}

/// The index of a file that will grow piece by piece.
pub fn growing_index(formats: &[TrackFormat]) -> Vec<u8> {
    let mut body = movie_header(0, formats.len() as u32);
    let mut extends = Vec::new();
    for (number, format) in formats.iter().enumerate() {
        let id = number as u32 + 1;
        body.extend(track(&TrackTable::new(format.clone()), id, 0));
        let mut defaults = id.to_be_bytes().to_vec();
        defaults.extend([0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        extends.extend(versioned(b"trex", 0, 0, &defaults));
    }
    body.extend(boxed(b"mvex", &extends));
    boxed(b"moov", &body)
}

/// One self-contained piece of a growing file. The media of each track follows in the same order.
/// `pieces`: track number (from 0), time of its first sample, samples.
pub fn fragment(sequence: u32, pieces: &[(usize, u64, &[Sample])]) -> Vec<u8> {
    let build = |header_size: u32| {
        let mut body = versioned(b"mfhd", 0, 0, &sequence.to_be_bytes());
        let mut position = header_size + 8;
        for (number, time, samples) in pieces {
            let mut run = (samples.len() as u32).to_be_bytes().to_vec();
            run.extend(position.to_be_bytes());
            for sample in *samples {
                run.extend(sample.duration.to_be_bytes());
                run.extend(sample.size.to_be_bytes());
                run.extend(if sample.key { 0x0200_0000u32 } else { 0x0101_0000 }.to_be_bytes());
                position += sample.size;
            }
            let id = (*number as u32 + 1).to_be_bytes();
            body.extend(boxed(
                b"traf",
                &join(&[
                    &versioned(b"tfhd", 0, 0x02_0000, &id),
                    &versioned(b"tfdt", 1, 0, &time.to_be_bytes()),
                    &versioned(b"trun", 0, 0x701, &run),
                ]),
            ));
        }
        boxed(b"moof", &body)
    };
    let size = build(0).len() as u32;
    build(size)
}

fn movie_header(length: u64, tracks: u32) -> Vec<u8> {
    let mut body = vec![0; 16];
    body.extend(MOVIE_RATE.to_be_bytes());
    body.extend(length.to_be_bytes());
    body.extend([0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    body.extend(MATRIX);
    body.extend([0; 24]);
    body.extend((tracks + 1).to_be_bytes());
    versioned(b"mvhd", 1, 0, &body)
}

fn track(table: &TrackTable, id: u32, base: u64) -> Vec<u8> {
    let (video, width, height) = match table.format.kind {
        TrackKind::Video { width, height } => (true, width, height),
        TrackKind::Audio => (false, 0, 0),
    };
    let length = scaled(table.length(), table.format.rate, MOVIE_RATE);

    let mut header = vec![0; 16];
    header.extend(id.to_be_bytes());
    header.extend([0; 4]);
    header.extend(length.to_be_bytes());
    header.extend([0; 12]);
    header.extend(if video { [0, 0, 0, 0] } else { [1, 0, 0, 0] });
    header.extend(MATRIX);
    header.extend((width << 16).to_be_bytes());
    header.extend((height << 16).to_be_bytes());
    let header = versioned(b"tkhd", 1, 3, &header);

    let mut edit = 1u32.to_be_bytes().to_vec();
    edit.extend(length.to_be_bytes());
    edit.extend(table.skip.to_be_bytes());
    edit.extend([0, 1, 0, 0]);
    let edit = boxed(b"edts", &versioned(b"elst", 1, 0, &edit));
    // Growing files do not know their length yet: an edit would hide everything.
    let edit = if table.samples.is_empty() { Vec::new() } else { edit };

    let mut media = vec![0; 16];
    media.extend(table.format.rate.to_be_bytes());
    media.extend(table.stored().to_be_bytes());
    media.extend([0x55, 0xC4, 0, 0]);
    let media = versioned(b"mdhd", 1, 0, &media);

    let handler: &[u8] = if video { b"\0\0\0\0vide\0\0\0\0\0\0\0\0\0\0\0\0Video\0" } else { b"\0\0\0\0soun\0\0\0\0\0\0\0\0\0\0\0\0Audio\0" };
    let handler = versioned(b"hdlr", 0, 0, handler);
    let kind = if video { versioned(b"vmhd", 0, 1, &[0; 8]) } else { versioned(b"smhd", 0, 0, &[0; 4]) };
    let references = boxed(b"dinf", &versioned(b"dref", 0, 0, &join(&[&[0, 0, 0, 1], &versioned(b"url ", 0, 1, &[])])));
    let information = boxed(b"minf", &join(&[&kind, &references, &sample_tables(table, base)]));
    boxed(b"trak", &join(&[&header, &edit, &boxed(b"mdia", &join(&[&media, &handler, &information]))]))
}

fn sample_tables(table: &TrackTable, base: u64) -> Vec<u8> {
    let description = versioned(b"stsd", 0, 0, &join(&[&[0, 0, 0, 1], &table.format.entry]));

    let mut runs: Vec<(u32, u32)> = Vec::new();
    for sample in &table.samples {
        match runs.last_mut() {
            Some((count, duration)) if *duration == sample.duration => *count += 1,
            _ => runs.push((1, sample.duration)),
        }
    }
    let times = versioned(b"stts", 0, 0, &pairs(&runs));

    let mut sizes = vec![0; 4];
    sizes.extend((table.samples.len() as u32).to_be_bytes());
    table.samples.iter().for_each(|s| sizes.extend(s.size.to_be_bytes()));
    let sizes = versioned(b"stsz", 0, 0, &sizes);

    let mut groups: Vec<(u32, u32)> = Vec::new();
    for (number, chunk) in table.chunks.iter().enumerate() {
        if groups.last().is_none_or(|(_, samples)| *samples != chunk.samples) {
            groups.push((number as u32 + 1, chunk.samples));
        }
    }
    let mut chunks = (groups.len() as u32).to_be_bytes().to_vec();
    for (first, samples) in groups {
        chunks.extend(first.to_be_bytes());
        chunks.extend(samples.to_be_bytes());
        chunks.extend([0, 0, 0, 1]);
    }
    let chunks = versioned(b"stsc", 0, 0, &chunks);

    let mut offsets = (table.chunks.len() as u32).to_be_bytes().to_vec();
    table.chunks.iter().for_each(|c| offsets.extend((c.offset + base).to_be_bytes()));
    let offsets = versioned(b"co64", 0, 0, &offsets);

    let mut parts = join(&[&description, &times, &chunks, &sizes, &offsets]);
    if table.is_video() && !table.samples.is_empty() {
        let keys: Vec<u32> = (1..).zip(&table.samples).filter(|(_, s)| s.key).map(|(n, _)| n).collect();
        let mut list = (keys.len() as u32).to_be_bytes().to_vec();
        keys.iter().for_each(|k| list.extend(k.to_be_bytes()));
        parts.extend(versioned(b"stss", 0, 0, &list));
    }
    boxed(b"stbl", &parts)
}

fn pairs(list: &[(u32, u32)]) -> Vec<u8> {
    let mut output = (list.len() as u32).to_be_bytes().to_vec();
    for (a, b) in list {
        output.extend(a.to_be_bytes());
        output.extend(b.to_be_bytes());
    }
    output
}

/// Writes a finished file with the index in front, so it starts playing before it is fully read.
/// Chunk offsets in `tables` count from the first byte that `media` writes.
pub fn write(path: &Path, tables: &[TrackTable], media: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let total: u64 = tables.iter().flat_map(|t| &t.samples).map(|s| s.size as u64).sum();
    let kind = file_type();
    let base = kind.len() as u64 + index(tables, 0).len() as u64 + 16;
    let file = File::create(path).with_context(|| format!("No se pudo crear {}", path.display()))?;
    let mut file = BufWriter::with_capacity(COPY_BLOCK, file);
    file.write_all(&kind)?;
    file.write_all(&index(tables, base))?;
    file.write_all(&media_header(total + 16))?;
    media(&mut file).context("No se pudo escribir el vídeo")?;
    ensure!(file.stream_position()? == base + total, "El vídeo se quedó a medias");
    file.flush().context("No se pudo escribir el vídeo")?;
    Ok(())
}

/// `size` includes these 16 bytes.
pub fn media_header(size: u64) -> [u8; 16] {
    let mut header = [0, 0, 0, 1, b'm', b'd', b'a', b't', 0, 0, 0, 0, 0, 0, 0, 0];
    header[8..].copy_from_slice(&size.to_be_bytes());
    header
}

/// A file that has been written before.
#[derive(Debug)]
pub struct Movie {
    pub tracks: Vec<TrackTable>,
}

impl Movie {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("No se pudo abrir {}", path.display()))?;
        let end = file.metadata()?.len();
        let mut at = 0;
        // The last index is the good one: recordings start with a provisional one.
        let mut found = None;
        while at + 8 <= end {
            file.seek(SeekFrom::Start(at))?;
            let mut header = [0; 16];
            let read = file.read(&mut header)?;
            let mut size = u32::from_be_bytes(header[..4].try_into()?) as u64;
            let mut skip = 8;
            if size == 1 && read == 16 {
                size = u64::from_be_bytes(header[8..].try_into()?);
                skip = 16;
            } else if size == 0 {
                size = end - at;
            }
            ensure!(size >= skip && at + size <= end, "El vídeo está dañado");
            if &header[4..8] == b"moov" {
                found = Some((at + skip, size - skip));
            }
            at += size;
        }
        let (start, size) = found.context("El vídeo no tiene índice")?;
        ensure!(size < 1 << 30, "El vídeo está dañado");
        let mut body = vec![0; size as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut body)?;
        let tracks = children(&body).filter(|(name, _)| *name == b"trak").map(|(_, b)| read_track(b)).collect::<Result<_>>()?;
        Ok(Self { tracks })
    }

    pub fn video(&self) -> Option<&TrackTable> {
        self.tracks.iter().find(|t| t.is_video())
    }

    pub fn seconds(&self) -> f64 {
        self.video().map_or(0.0, |t| t.length() as f64 / t.format.rate as f64)
    }

    pub fn fps(&self) -> f64 {
        let Some(video) = self.video().filter(|v| !v.samples.is_empty()) else { return 0.0 };
        // The pace of the parts that move: still moments have few pictures, far from each other.
        let mut durations: Vec<u32> = video.samples.iter().map(|s| s.duration).filter(|d| *d > 0).collect();
        durations.sort_unstable();
        durations.get(durations.len() / 10).map_or(0.0, |d| video.format.rate as f64 / *d as f64)
    }

    pub fn codec(&self) -> Option<Codec> {
        match self.video()?.format.entry.get(4..8)? {
            b"avc1" | b"avc3" => Some(Codec::H264),
            b"hvc1" | b"hev1" => Some(Codec::Hevc),
            b"av01" => Some(Codec::Av1),
            _ => None,
        }
    }
}

fn children(body: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    let mut rest = body;
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let name = rest.get(4..8)?.try_into().ok()?;
        let inside = rest.get(8..size)?;
        rest = &rest[size..];
        Some((name, inside))
    })
}

fn child<'a>(body: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    children(body).find(|(n, _)| *n == name).map(|(_, b)| b)
}

/// Big-endian numbers one after another.
struct Numbers<'a>(&'a [u8]);

impl Numbers<'_> {
    fn u32(&mut self) -> Result<u32> {
        let (value, rest) = self.0.split_first_chunk().context("El vídeo está dañado")?;
        self.0 = rest;
        Ok(u32::from_be_bytes(*value))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok((self.u32()? as u64) << 32 | self.u32()? as u64)
    }

    /// 64 bits in newer versions of a box, 32 in the old one.
    fn wide(&mut self, wide: bool) -> Result<u64> {
        if wide { self.u64() } else { Ok(self.u32()? as u64) }
    }

    /// A count that cannot be larger than what the box really holds.
    fn count(&mut self, entry: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        ensure!(count <= self.0.len() / entry, "El vídeo está dañado");
        Ok(count)
    }
}

fn read_track(body: &[u8]) -> Result<TrackTable> {
    const BROKEN: &str = "El vídeo está dañado";
    let media = child(body, b"mdia").context(BROKEN)?;
    let table = child(media, b"minf").and_then(|m| child(m, b"stbl")).context(BROKEN)?;
    let part = |name: &[u8; 4]| child(table, name).context(BROKEN);

    let header = child(media, b"mdhd").context(BROKEN)?;
    let wide = header.first() == Some(&1);
    let rate = Numbers(header.get(if wide { 20 } else { 12 }..).context(BROKEN)?).u32()?;
    ensure!(rate > 0, BROKEN);

    let entry = part(b"stsd")?.get(8..).context(BROKEN)?.to_vec();
    let video = child(media, b"hdlr").and_then(|h| h.get(8..12)) == Some(b"vide");
    let kind = if video {
        let size = |at: usize| entry.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u32).context(BROKEN);
        TrackKind::Video { width: size(32)?, height: size(34)? }
    } else {
        TrackKind::Audio
    };

    let mut sizes = Numbers(part(b"stsz")?);
    sizes.u32()?;
    let same = sizes.u32()?;
    let count = if same == 0 { sizes.count(4)? } else { sizes.u32()? as usize };
    ensure!(count < 1 << 26, BROKEN);
    let mut samples = Vec::with_capacity(count);
    for _ in 0..count {
        samples.push(Sample { duration: 0, size: if same == 0 { sizes.u32()? } else { same }, key: false });
    }

    let mut times = Numbers(part(b"stts")?);
    times.u32()?;
    let mut at = 0;
    for _ in 0..times.count(8)? {
        let (run, duration) = (times.u32()? as usize, times.u32()?);
        let end = (at + run).min(count);
        samples[at..end].iter_mut().for_each(|s| s.duration = duration);
        at = end;
    }

    match child(table, b"stss") {
        Some(keys) => {
            let mut keys = Numbers(keys);
            keys.u32()?;
            for _ in 0..keys.count(4)? {
                let number = keys.u32()? as usize;
                samples.get_mut(number.wrapping_sub(1)).context(BROKEN)?.key = true;
            }
        }
        None => samples.iter_mut().for_each(|s| s.key = true),
    }

    let (mut offsets, wide) = match child(table, b"co64") {
        Some(b) => (Numbers(b), true),
        None => (Numbers(part(b"stco")?), false),
    };
    offsets.u32()?;
    let total = offsets.count(if wide { 8 } else { 4 })?;
    let mut chunks = Vec::with_capacity(total);
    for _ in 0..total {
        chunks.push(Chunk { offset: offsets.wide(wide)?, samples: 0 });
    }
    let mut groups = Numbers(part(b"stsc")?);
    groups.u32()?;
    for _ in 0..groups.count(12)? {
        let (first, inside, _) = (groups.u32()? as usize, groups.u32()?, groups.u32()?);
        chunks.iter_mut().skip(first.wrapping_sub(1)).for_each(|c| c.samples = inside);
    }
    if chunks.iter().map(|c| c.samples as usize).sum::<usize>() != count {
        bail!(BROKEN);
    }

    let mut result = TrackTable { format: TrackFormat { kind, rate, entry }, samples, chunks, skip: 0, shown: None };
    if child(table, b"ctts").is_none()
        && let Some(list) = child(body, b"edts").and_then(|e| child(e, b"elst"))
    {
        let wide = list.first() == Some(&1);
        let mut list = Numbers(list);
        list.u32()?;
        if list.u32()? == 1 {
            let (_, start) = (list.wide(wide)?, list.wide(wide)?);
            result.skip = start.min(result.stored());
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_can_be_read() {
        let path = std::env::temp_dir().join(format!("moviola-mp4-{}.mp4", std::process::id()));
        let sample = |size, key| Sample { duration: 1500, size, key };
        let mut video = TrackTable::new(TrackFormat::video(1280, 720, crate::bitstream::video_entry(Codec::H264, 1280, 720, &[])));
        let mut audio = TrackTable::new(TrackFormat::audio(crate::bitstream::audio_entry(192_000)));
        video.push(0, &[sample(3, true), sample(2, false)]);
        audio.push(5, &[Sample { duration: 1024, size: 4, key: true }]);
        video.push(9, &[sample(1, true)]);
        video.skip = 1500;
        write(&path, &[video, audio], |file| Ok(file.write_all(b"VVVvvAAAAW")?)).unwrap();

        let movie = Movie::open(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let video = movie.video().unwrap();
        assert_eq!(video.format.kind, TrackKind::Video { width: 1280, height: 720 });
        assert_eq!(video.samples, [sample(3, true), sample(2, false), sample(1, true)]);
        assert_eq!((video.skip, video.length()), (1500, 3000));
        assert_eq!(bytes[video.chunks[1].offset as usize], b'W');
        assert_eq!(bytes[movie.tracks[1].chunks[0].offset as usize], b'A');
        assert_eq!(movie.codec(), Some(Codec::H264));
        assert_eq!(movie.fps(), 60.0);
    }

    #[test]
    fn stillness_does_not_count_for_the_pace() {
        let mut video = TrackTable::new(TrackFormat::video(1280, 720, crate::bitstream::video_entry(Codec::H264, 1280, 720, &[])));
        let samples = |count, duration| vec![Sample { duration, size: 1, key: false }; count];
        video.push(0, &samples(150, VIDEO_RATE / 10));
        video.push(150, &samples(60, VIDEO_RATE / 60));
        assert_eq!(Movie { tracks: vec![video] }.fps(), 60.0);
    }
}
