//! Captures a window for a while and saves a clip and a recording.
//! `record <title or "screen"> <seconds> <clip seconds> <folder> [codec] [height] [fps] [memory MB]`

use std::{path::PathBuf, sync::mpsc, time::Duration};

use moviola_core::{media::Codec, settings::Quality};
use moviola_windows::{capture::Source, desktop, process::ProcessMeter, session::*, sound::Origin};

fn main() {
    let arg = |n: usize| std::env::args().nth(n);
    let number = |n: usize, or: u32| arg(n).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (title, folder) = (arg(1).unwrap(), PathBuf::from(arg(4).unwrap()));
    let (seconds, clip) = (number(2, 10), number(3, 5));
    let codec = match arg(5).as_deref() {
        Some("hevc") => Codec::Hevc,
        Some("av1") => Codec::Av1,
        _ => Codec::H264,
    };
    desktop::use_real_pixels();
    let (source, native, sound) = if title == "screen" {
        let monitor = desktop::monitors().remove(0);
        (Source::Monitor(monitor.handle), monitor.area.size(), Origin::Computer)
    } else {
        let window = desktop::windows().into_iter().find(|w| w.title.contains(&title)).expect("window");
        (Source::Window(window.window), desktop::client_area(window.handle()).unwrap().size(), Origin::Program(window.process))
    };
    let mut quality = Quality { height: Some(number(6, 0)).filter(|h| *h > 0), fps: number(7, 60), bitrate_mbps: 0, codec };
    quality.bitrate_mbps = quality.recommended_bitrate(native);
    let session = Session::start(SessionSettings {
        source,
        native,
        quality,
        cursor: true,
        sounds: vec![(sound, 1.0)],
        seconds: clip,
        memory_mb: number(8, 512),
        buffer_folder: folder.join("buffer"),
    })
    .unwrap();
    println!("{native:?} -> {quality:?} with {}", session.encoder_name);
    let mut meter = ProcessMeter::new(std::process::id()).unwrap();
    meter.sample();
    std::thread::sleep(Duration::from_secs(1));
    session.start_recording(folder.join("recording.mp4"), folder.join("recording.jpg")).unwrap();
    std::thread::sleep(Duration::from_secs(seconds as u64 - 1));
    let usage = meter.sample();
    println!(
        "{} pictures, {} skipped, {:.1} s ready, {} MB of video in memory, {:.2} % CPU, {:.0} MB",
        session.pictures(), session.skipped(), session.available_seconds(), session.memory() / 1_000_000, usage.cpu, usage.memory_mb
    );
    let (done, result) = mpsc::channel();
    session.save_clip(clip, folder.join("clip.mp4"), folder.join("clip.jpg"), move |r| done.send(r).unwrap());
    println!("clip: {:?}", result.recv().unwrap());
    println!("recording: {:?}", session.stop_recording());
    println!("problem: {:?}", session.problem());
    drop(session);
    println!("stopped");
}
