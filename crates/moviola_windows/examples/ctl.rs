//! Talks to the engine: `ctl clip 10`, `ctl record`, `ctl reload`, `ctl quit`, `ctl usage`, `ctl f8`.
use moviola_windows::{engine_link::{self, Command}, process::ProcessMeter};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn main() {
    let arg = |n: usize| std::env::args().nth(n).unwrap_or_default();
    match arg(1).as_str() {
        "clip" => println!("{}", engine_link::send(Command::Clip(arg(2).parse().unwrap()))),
        "record" => println!("{}", engine_link::send(Command::ToggleRecording)),
        "reload" => println!("{}", engine_link::send(Command::Reload)),
        "quit" => println!("{}", engine_link::send(Command::Quit)),
        "copy" => moviola_windows::share::copy_file(std::path::Path::new(&arg(2))).unwrap(),
        "resize" => {
            use windows::Win32::UI::WindowsAndMessaging::*;
            let game = moviola_windows::desktop::windows().into_iter().find(|w| w.title == "Moviola test game").unwrap();
            unsafe { SetWindowPos(game.handle(), Some(HWND_BOTTOM), 60, 60, 1000, 700, SWP_NOACTIVATE).unwrap() };
        }
        "f8" => unsafe {
            keybd_event(VK_F8.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
            keybd_event(VK_F8.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        },
        _ => {
            let mut meter = ProcessMeter::new(engine_link::process_id().expect("engine")).unwrap();
            meter.sample();
            std::thread::sleep(std::time::Duration::from_secs(4));
            let usage = meter.sample();
            println!("engine: {:.2} % CPU, {:.1} MB", usage.cpu, usage.memory_mb);
        }
    }
}
