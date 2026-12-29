//! Keys that work while the game is in front.

use moviola_core::settings::Hotkey;
use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Clip(u32),
    ToggleRecording,
}

/// Windows only reports exact combinations, but in a game some other key is often held down: running with
/// Shift must not stop F8 from working. Each combination goes to the action that asks for the most of it.
fn combinations(wanted: &[(Hotkey, Action)]) -> Vec<(Hotkey, Action)> {
    let mut codes: Vec<u32> = wanted.iter().map(|(key, _)| key.code).collect();
    codes.sort_unstable();
    codes.dedup();
    let mut all = Vec::new();
    for code in codes {
        for held in 0..8 {
            let pressed = Hotkey { ctrl: held & 1 != 0, alt: held & 2 != 0, shift: held & 4 != 0, code };
            let fits = |k: &Hotkey| k.code == code && (!k.ctrl || pressed.ctrl) && (!k.alt || pressed.alt) && (!k.shift || pressed.shift);
            let demands = |k: &Hotkey| [k.ctrl, k.alt, k.shift].iter().filter(|m| **m).count();
            // The first one wins a tie, and `max_by_key` keeps the last.
            if let Some((_, action)) = wanted.iter().rev().filter(|(k, _)| fits(k)).max_by_key(|(k, _)| demands(k)) {
                all.push((pressed, *action));
            }
        }
    }
    all
}

pub struct Keys {
    window: HWND,
    active: Vec<Action>,
    wanted: Vec<(Hotkey, Action)>,
}

impl Keys {
    pub fn new(window: HWND) -> Self {
        Self { window, active: Vec::new(), wanted: Vec::new() }
    }

    /// Returns the keys that another program already has.
    pub fn set(&mut self, wanted: Vec<(Hotkey, Action)>) -> Vec<Hotkey> {
        if wanted == self.wanted {
            return Vec::new();
        }
        self.clear();
        let mut taken = Vec::new();
        for (key, action) in combinations(&wanted) {
            let mut modifiers = MOD_NOREPEAT;
            for (held, flag) in [(key.ctrl, MOD_CONTROL), (key.alt, MOD_ALT), (key.shift, MOD_SHIFT)] {
                if held {
                    modifiers |= flag;
                }
            }
            let result = unsafe { RegisterHotKey(Some(self.window), self.active.len() as i32, modifiers, key.code) };
            if result.is_ok() {
                self.active.push(action);
            } else if wanted.iter().any(|(k, _)| *k == key) {
                taken.push(key);
            }
        }
        self.wanted = wanted;
        taken
    }

    pub fn clear(&mut self) {
        for id in 0..self.active.len() {
            unsafe {
                let _ = UnregisterHotKey(Some(self.window), id as i32);
            }
        }
        self.active.clear();
        self.wanted.clear();
    }

    pub fn action(&self, id: usize) -> Option<Action> {
        self.active.get(id).copied()
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_works_whatever_else_is_held() {
        let f8 = Hotkey::function(8);
        let all = combinations(&[(f8, Action::Clip(30)), (Hotkey { alt: true, ..f8 }, Action::Clip(120))]);
        let of = |ctrl, alt, shift| all.iter().find(|(k, _)| *k == Hotkey { ctrl, alt, shift, code: f8.code }).map(|(_, a)| *a);
        assert_eq!(all.len(), 8);
        assert_eq!(of(false, false, true), Some(Action::Clip(30)));
        assert_eq!(of(true, false, true), Some(Action::Clip(30)));
        assert_eq!(of(false, true, false), Some(Action::Clip(120)));
        assert_eq!(of(false, true, true), Some(Action::Clip(120)));
    }

    #[test]
    fn a_combination_never_works_with_less() {
        let all = combinations(&[(Hotkey { alt: true, ..Hotkey::function(9) }, Action::ToggleRecording)]);
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|(k, _)| k.alt));
    }
}
