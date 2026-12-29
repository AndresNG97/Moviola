//! Cuts, shrinks and plays a clip: `edit <clip> <folder> <from> <to> <MB>`.
use std::{path::PathBuf, time::{Duration, Instant}};
use moviola_core::{library::ClipInfo, shrink, trim};
use moviola_windows::{player::Player, transcode};

fn main() {
    let arg = |n: usize| std::env::args().nth(n).unwrap();
    let (clip, folder) = (PathBuf::from(arg(1)), PathBuf::from(arg(2)));
    let (from, to): (f64, f64) = (arg(3).parse().unwrap(), arg(4).parse().unwrap());
    let info = ClipInfo::read(&clip).unwrap();
    println!("{info:?} decodes: {}", transcode::can_decode(&clip));
    let cut = folder.join("cut.mp4");
    trim::trim(&clip, &cut, from, to).unwrap();
    println!("cut: {:?}", ClipInfo::read(&cut).unwrap());
    for (name, source, from, to) in [("small", &clip, from, to), ("small-cut", &cut, 0.0, to - from)] {
        let start = Instant::now();
        let plan = shrink::plan((info.width, info.height), info.fps, to - from, arg(5).parse().unwrap());
        let target = folder.join(format!("{name}.mp4"));
        let result = transcode::shrink(source, &target, from, to, plan, &mut |_| true);
        println!("{name}: {result:?} {plan:?} in {:.2?}: {:?} {} bytes", start.elapsed(), ClipInfo::read(&target), target.metadata().map_or(0, |m| m.len()));
    }
    let mut player = Player::open(&cut, 1280, || {}).unwrap();
    player.set_volume(0.02);
    let start = Instant::now();
    let (mut pictures, mut bright) = (0, Vec::new());
    let mut playing = false;
    while start.elapsed() < Duration::from_secs(3) {
        if player.is_ready() && !playing { playing = true; player.play(); println!("ready in {:.2?}, {:.3} s", start.elapsed(), player.duration()); }
        let time = player.time();
        if let Some((size, pixels)) = player.picture().unwrap() {
            pictures += 1;
            let light = pixels[(size.0 as usize * 300 + 40) * 4 + 0] > 200 && pixels[(size.0 as usize * 100 + 40) * 4] > 200;
            if light && bright.last().is_none_or(|b: &f64| time - b > 0.5) { bright.push(time) }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    println!("{pictures} pictures, flashes at {bright:.3?}, problem {:?}", player.problem());
    player.pause(); player.seek(0.5); std::thread::sleep(Duration::from_millis(300));
    println!("after seeking: {:.3}, picture {}", player.time(), player.picture().unwrap().is_some());
}
