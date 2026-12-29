//! Measures the delay of the sound encoder: a file with a click exactly at second one.
use std::sync::Arc;
use moviola_core::{bitstream, media::*, mp4::{Sample, TrackFormat, TrackTable, write}};
use moviola_windows::{aac::AacEncoder, gpu::Gpu};

fn main() {
    let _gpu = Gpu::new().unwrap();
    let mut encoder = AacEncoder::new(192_000).unwrap();
    let mut packets = Vec::new();
    for block in 0..100usize {
        let mut frames = [[0.0f32; 2]; AUDIO_BLOCK];
        for (n, f) in frames.iter_mut().enumerate() {
            if (48_000..48_040).contains(&(block * AUDIO_BLOCK + n)) { *f = [0.9; 2] }
        }
        encoder.encode(&frames, |p| packets.push(p)).unwrap();
    }
    encoder.finish(|p| packets.push(p)).unwrap();
    let mut table = TrackTable::new(TrackFormat::audio(bitstream::audio_entry(192_000)));
    let samples: Vec<Sample> = packets.iter().map(|p| Sample { duration: 1024, size: p.data.len() as u32, key: true }).collect();
    table.push(0, &samples);
    println!("first packet at {}, {} packets", packets[0].time, packets.len());
    let bytes: Arc<Vec<u8>> = Arc::new(packets.concat_data());
    write(std::path::Path::new(&std::env::args().nth(1).unwrap()), &[table], |f| Ok(f.write_all(&bytes)?)).unwrap();
}

trait Concat { fn concat_data(&self) -> Vec<u8>; }
impl Concat for Vec<Packet> { fn concat_data(&self) -> Vec<u8> { self.iter().flat_map(|p| p.data.clone()).collect() } }
