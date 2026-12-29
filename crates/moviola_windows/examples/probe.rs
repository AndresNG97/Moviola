//! What this computer can compress and play.
use moviola_core::media::Codec;
use moviola_windows::{desktop, encoder, evidence::Computer, gpu::Gpu, sound};
use moviola_core::games::Evidence;

fn main() {
    let _gpu = Gpu::new().unwrap();
    for codec in Codec::ALL {
        println!("{}: encoder {}", codec.label(), encoder::is_available(codec));
    }
    println!("{:#?}", sound::microphones().len());
    println!("{:#?}", Computer::scan().installed());
    for w in desktop::windows() {
        println!("{:?} {:?}", w.exe.file_name(), desktop::client_area(w.handle()));
    }
}
