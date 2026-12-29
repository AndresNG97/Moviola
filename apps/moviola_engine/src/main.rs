//! The part of Moviola that is always there. It waits for a game, remembers its last moments and saves
//! them when asked. Without a game it does nothing at all.
#![windows_subsystem = "windows"]

mod director;
mod host;
mod keys;
mod notice;

use std::{fs::OpenOptions, io::Write};

use moviola_windows::{clock, desktop, paths, process};

use director::Director;
use host::Host;

fn main() {
    let Some(_only_one) = process::claim_single_instance("MoviolaEngineInstance") else { return };
    desktop::use_real_pixels();
    let host = match Host::new() {
        Ok(host) => host,
        Err(error) => return log(&error),
    };
    let mut director = Director::new(&host);
    loop {
        let events = host.pump();
        if events.contains(&host::Event::Quit) {
            break;
        }
        director.step(events);
        host.sleep(director.next_check());
    }
}

pub fn log(error: &anyhow::Error) {
    let path = paths::home().join("engine.log");
    let _ = std::fs::create_dir_all(paths::home());
    // Only the latest problems matter.
    let large = path.metadata().is_ok_and(|m| m.len() > 64 * 1024);
    if let Ok(mut file) = OpenOptions::new().create(true).write(true).truncate(large).append(!large).open(path) {
        let _ = writeln!(file, "{} {error:#}", clock::stamp());
    }
}
