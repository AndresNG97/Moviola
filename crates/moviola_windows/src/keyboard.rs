//! Reads the key that the user chooses for something, exactly as the engine will ask Windows for it.

use moviola_core::settings::Hotkey;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT};

pub enum Choice {
    Key(Hotkey),
    /// Alone it would get in the way of writing.
    NeedsModifier,
    Cancel,
}

fn is_down(code: u32) -> bool {
    unsafe { GetAsyncKeyState(code as i32) < 0 }
}

/// What is being pressed at this moment, if it means something.
pub fn choice() -> Option<Choice> {
    if is_down(VK_ESCAPE.0 as u32) {
        return Some(Choice::Cancel);
    }
    // Function keys, keypad, navigation, digits and letters.
    let alone = (0x70..=0x87).chain(0x60..=0x69).chain(0x21..=0x24).chain(0x2D..=0x2E);
    let accompanied = (0x30..=0x39).chain(0x41..=0x5A);
    let held = |code: u16| is_down(code as u32);
    let (ctrl, alt, shift) = (held(VK_CONTROL.0), held(VK_MENU.0), held(VK_SHIFT.0));
    if let Some(code) = alone.into_iter().find(|c| is_down(*c)) {
        return Some(Choice::Key(Hotkey { ctrl, alt, shift, code }));
    }
    let code = accompanied.into_iter().find(|c| is_down(*c))?;
    Some(if ctrl || alt { Choice::Key(Hotkey { ctrl, alt, shift, code }) } else { Choice::NeedsModifier })
}
