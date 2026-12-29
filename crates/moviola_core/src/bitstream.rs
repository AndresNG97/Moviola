//! Turns what hardware encoders emit into what MP4 files store.

use crate::{
    media::{AUDIO_RATE, Codec},
    mp4::boxed,
};

/// Repacks one encoded picture and, on key pictures, finds the decoder configuration.
/// Encoders separate units with start codes; MP4 prefixes each one with its length.
pub fn repack(codec: Codec, data: &[u8], configuration: &mut Option<Vec<u8>>) -> Vec<u8> {
    match codec {
        Codec::H264 | Codec::Hevc => repack_nal(codec, data, configuration),
        Codec::Av1 => repack_obu(data, configuration),
    }
}

/// The contents between start codes, without them.
pub fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i + 2] > 1 {
            i += 3;
        } else if data[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let ends = starts.iter().skip(1).map(|s| s - 3).chain([data.len()]);
    let trimmed = |start: usize, end: usize| {
        let mut unit = &data[start..end];
        // The fourth byte of a long start code, or padding.
        while let [rest @ .., 0] = unit {
            unit = rest;
        }
        unit
    };
    starts.iter().zip(ends).map(|(s, e)| trimmed(*s, e)).filter(|u| !u.is_empty()).collect()
}

fn repack_nal(codec: Codec, data: &[u8], configuration: &mut Option<Vec<u8>>) -> Vec<u8> {
    let mut output = Vec::with_capacity(data.len() + 16);
    let (mut video, mut sequence, mut picture) = (None, None, None);
    for unit in units(data) {
        let kind = if codec == Codec::H264 { unit[0] & 0x1F } else { (unit[0] >> 1) & 0x3F };
        match (codec, kind) {
            (Codec::H264, 7) | (Codec::Hevc, 33) => sequence = Some(unit),
            (Codec::H264, 8) | (Codec::Hevc, 34) => picture = Some(unit),
            (Codec::Hevc, 32) => video = Some(unit),
            // Access unit delimiters say nothing inside an MP4.
            (Codec::H264, 9) | (Codec::Hevc, 35) => {}
            _ => {
                output.extend((unit.len() as u32).to_be_bytes());
                output.extend(unit);
            }
        }
    }
    if configuration.is_none()
        && let (Some(sequence), Some(picture)) = (sequence, picture)
    {
        *configuration = match codec {
            Codec::H264 => avc_configuration(sequence, picture),
            _ => video.and_then(|video| hevc_configuration(video, sequence, picture)),
        };
    }
    output
}

fn avc_configuration(sequence: &[u8], picture: &[u8]) -> Option<Vec<u8>> {
    let profile = *sequence.get(1)?;
    let mut body = vec![1, profile, *sequence.get(2)?, *sequence.get(3)?, 0xFF, 0xE1];
    body.extend((sequence.len() as u16).to_be_bytes());
    body.extend(sequence);
    body.push(1);
    body.extend((picture.len() as u16).to_be_bytes());
    body.extend(picture);
    if profile >= 100 {
        // 4:2:0, 8 bits, no extensions.
        body.extend([0xFD, 0xF8, 0xF8, 0]);
    }
    Some(boxed(b"avcC", &body))
}

fn hevc_configuration(video: &[u8], sequence: &[u8], picture: &[u8]) -> Option<Vec<u8>> {
    let plain = without_emulation(sequence);
    let layers = ((plain.get(2)? >> 1) & 7) + 1;
    let nested = plain[2] & 1;
    let mut body = vec![1];
    // Profile, tier and level sit right after the header.
    body.extend(plain.get(3..15)?);
    // No spatial segmentation, unknown parallelism, 4:2:0, 8 bits, unknown frame rate.
    body.extend([0xF0, 0, 0xFC, 0xFD, 0xF8, 0xF8, 0, 0, layers << 3 | nested << 2 | 3, 3]);
    for (kind, unit) in [(32u8, video), (33, sequence), (34, picture)] {
        body.push(0x80 | kind);
        body.extend([0, 1]);
        body.extend((unit.len() as u16).to_be_bytes());
        body.extend(unit);
    }
    Some(boxed(b"hvcC", &body))
}

fn without_emulation(unit: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(unit.len());
    for byte in unit {
        if *byte != 3 || !output.ends_with(&[0, 0]) {
            output.push(*byte);
        }
    }
    output
}

const OBU_SEQUENCE: u8 = 1;
const OBU_TEMPORAL_DELIMITER: u8 = 2;

fn repack_obu(data: &[u8], configuration: &mut Option<Vec<u8>>) -> Vec<u8> {
    let mut output = Vec::with_capacity(data.len());
    let mut at = 0;
    while at < data.len() {
        let header = data[at];
        let (kind, extended, sized) = ((header >> 3) & 15, header & 4 != 0, header & 2 != 0);
        let mut body = at + 1 + extended as usize;
        let mut length = data.len().saturating_sub(body);
        if sized {
            let Some((value, bytes)) = leb128(data.get(body..).unwrap_or_default()) else { break };
            body += bytes;
            length = value;
        }
        let end = (body + length).min(data.len());
        if kind != OBU_TEMPORAL_DELIMITER {
            output.extend(&data[at..end]);
        }
        if kind == OBU_SEQUENCE && configuration.is_none() {
            *configuration = av1_configuration(&data[body.min(end)..end], &data[at..end]);
        }
        at = end;
    }
    output
}

fn leb128(data: &[u8]) -> Option<(usize, usize)> {
    let mut value = 0usize;
    for (index, byte) in data.iter().take(8).enumerate() {
        value |= ((byte & 0x7F) as usize) << (index * 7);
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
    }
    None
}

fn av1_configuration(sequence: &[u8], whole: &[u8]) -> Option<Vec<u8>> {
    let mut bits = Bits { data: sequence, at: 0 };
    let profile = bits.take(3)? as u8;
    bits.take(1)?;
    let (mut level, mut tier) = (0, 0);
    if bits.take(1)? == 1 {
        level = bits.take(5)? as u8;
    } else {
        let mut decoder_model = false;
        if bits.take(1)? == 1 {
            bits.take(32)?;
            bits.take(32)?;
            if bits.take(1)? == 1 {
                bits.exponential()?;
            }
            decoder_model = bits.take(1)? == 1;
            if decoder_model {
                bits.take(5)?;
                bits.take(32)?;
                bits.take(10)?;
            }
        }
        let _ = decoder_model;
        bits.take(1)?;
        // Operating points; only the first one describes the whole stream.
        bits.take(5)?;
        bits.take(12)?;
        level = level.max(bits.take(5)? as u8);
        if level > 7 {
            tier = bits.take(1)? as u8;
        }
    }
    // 8 bits, 4:2:0.
    let mut body = vec![0x81, profile << 5 | level, tier << 7 | 0b0000_1100, 0];
    body.extend(whole);
    Some(boxed(b"av1C", &body))
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Option<u64> {
        let mut value = 0;
        for _ in 0..count {
            let byte = *self.data.get(self.at / 8)?;
            value = value << 1 | (byte >> (7 - self.at % 8) & 1) as u64;
            self.at += 1;
        }
        Some(value)
    }

    fn exponential(&mut self) -> Option<u64> {
        let mut zeros = 0;
        while self.take(1)? == 0 {
            zeros += 1;
        }
        Some((1 << zeros.min(32)) - 1 + self.take(zeros.min(32))?)
    }
}

/// How an MP4 describes the video track. `configuration` comes from `repack`.
pub fn video_entry(codec: Codec, width: u32, height: u32, configuration: &[u8]) -> Vec<u8> {
    let name = match codec {
        Codec::H264 => b"avc1",
        Codec::Hevc => b"hvc1",
        Codec::Av1 => b"av01",
    };
    let mut body = vec![0, 0, 0, 0, 0, 0, 0, 1];
    body.extend([0; 16]);
    body.extend((width as u16).to_be_bytes());
    body.extend((height as u16).to_be_bytes());
    body.extend([0, 0x48, 0, 0, 0, 0x48, 0, 0, 0, 0, 0, 0, 0, 1]);
    body.extend([0; 32]);
    body.extend([0, 0x18, 0xFF, 0xFF]);
    body.extend(configuration);
    // BT.709, limited range.
    body.extend(boxed(b"colr", b"nclx\0\x01\0\x01\0\x01\0"));
    body.extend(boxed(b"pasp", &[0, 0, 0, 1, 0, 0, 0, 1]));
    boxed(name, &body)
}

/// AAC-LC, stereo, 48 kHz.
pub fn audio_entry(bitrate: u32) -> Vec<u8> {
    let specific = [0x11, 0x90];
    let mut decoder = vec![0x40, 0x15, 0, 0, 0];
    decoder.extend(bitrate.to_be_bytes());
    decoder.extend(bitrate.to_be_bytes());
    decoder.extend(described(5, &specific));
    let mut stream = vec![0, 0, 0];
    stream.extend(described(4, &decoder));
    stream.extend(described(6, &[2]));
    let mut description = vec![0, 0, 0, 0];
    description.extend(described(3, &stream));

    let mut body = vec![0, 0, 0, 0, 0, 0, 0, 1];
    body.extend([0; 8]);
    body.extend([0, 2, 0, 16, 0, 0, 0, 0]);
    body.extend((AUDIO_RATE << 16).to_be_bytes());
    body.extend(boxed(b"esds", &description));
    boxed(b"mp4a", &body)
}

fn described(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut output = vec![tag, body.len() as u8];
    output.extend(body);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_codes_of_both_lengths_become_lengths() {
        let data = [0, 0, 0, 1, 9, 0xF0, 0, 0, 0, 1, 0x67, 100, 0, 42, 7, 0, 0, 0, 1, 0x68, 1, 2, 0, 0, 1, 0x65, 5, 0, 6];
        let mut configuration = None;
        assert_eq!(repack(Codec::H264, &data, &mut configuration), [0, 0, 0, 4, 0x65, 5, 0, 6]);
        let configuration = configuration.unwrap();
        assert_eq!(&configuration[4..12], b"avcC\x01\x64\x00\x2a");
        assert_eq!(&configuration[12..21], &[0xFF, 0xE1, 0, 5, 0x67, 100, 0, 42, 7]);
    }

    #[test]
    fn emulation_bytes_disappear() {
        assert_eq!(without_emulation(&[1, 0, 0, 3, 0, 0, 3, 1]), [1, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn av1_loses_its_temporal_delimiters() {
        // Delimiter, sequence header (profile 0, level 8, tier 0) and a frame.
        let sequence = [0b0000_0000, 0, 0b0000_0000, 0b0100_0000, 0];
        let mut data = vec![0x12, 0, 0x0A, 5];
        data.extend(sequence);
        data.extend([0x32, 2, 7, 7]);
        let mut configuration = None;
        let packed = repack(Codec::Av1, &data, &mut configuration);
        assert_eq!(packed, data[2..]);
        assert_eq!(&configuration.unwrap()[4..9], b"av1C\x81");
    }
}
