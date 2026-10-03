//! Keyboard (minifb) and gamepad (gilrs) -> NES controller masks, one per port; the gamepads
//! themselves are `basket_app::pads` (two ports, `Ports::Assigned`).
//!
//! [`NES_BUTTONS`] describes the eight buttons to the generic input code, in `Buttons` bit order
//! (`Buttons::NAMES`). The live layouts are `ui::input::KeyMap` (one per port) and
//! `ui::input::PadMap` (one layout every pad shares, whichever port it drives); the tables here
//! are their defaults.

use crate::ui::input::{ButtonSet, KeyMap, MenuRoles, PadMap};
#[cfg(test)]
use basket_app::pads::stick_to_dpad;
use gilrs::Button;
use minifb::Key;
use nes_core::Buttons;

const A: u16 = Buttons::A as u16;
const B: u16 = Buttons::B as u16;
const SELECT: u16 = Buttons::SELECT as u16;
const START: u16 = Buttons::START as u16;
const UP: u16 = Buttons::UP as u16;
const DOWN: u16 = Buttons::DOWN as u16;
const LEFT: u16 = Buttons::LEFT as u16;
const RIGHT: u16 = Buttons::RIGHT as u16;

/// Every button bit.
pub const ALL: u16 = 0xFF;

/// The controller's buttons, ordered as `Buttons` bits, and the ones the menus use: A confirms,
/// B backs out, SELECT and START turn pages (START also starts).
pub const NES_BUTTONS: ButtonSet = ButtonSet {
    names: &Buttons::NAMES,
    bits: &[A, B, SELECT, START, UP, DOWN, LEFT, RIGHT],
    roles: MenuRoles { up: UP, down: DOWN, left: LEFT, right: RIGHT, confirm: A, back: B, prev_page: SELECT, next_page: START, start: START },
};

/// The `Buttons` bit of a button name, as the generic code wants it.
pub fn bit(name: &str) -> u16 {
    Buttons::from_name(name).map(u16::from).unwrap_or(0)
}

pub fn default_keymap() -> KeyMap {
    KeyMap::new(NES_BUTTONS, KEYBOARD_MAP)
}

pub fn default_keymap_p2() -> KeyMap {
    KeyMap::new(NES_BUTTONS, KEYBOARD_MAP_P2)
}

pub fn default_padmap() -> PadMap {
    PadMap::new(NES_BUTTONS, GAMEPAD_MAP)
}

/// Default keyboard layout of player 1 (Strawberry's: Z = A, X = B).
pub const KEYBOARD_MAP: &[(Key, u16)] = &[
    (Key::Z, A),
    (Key::X, B),
    (Key::RightShift, SELECT),
    (Key::Enter, START),
    (Key::Up, UP),
    (Key::Down, DOWN),
    (Key::Left, LEFT),
    (Key::Right, RIGHT),
];

/// Default keyboard layout of player 2: the left hand on W A S D, buttons on F / G, 1 / 2.
pub const KEYBOARD_MAP_P2: &[(Key, u16)] = &[
    (Key::G, A),
    (Key::F, B),
    (Key::Key1, SELECT),
    (Key::Key2, START),
    (Key::W, UP),
    (Key::S, DOWN),
    (Key::A, LEFT),
    (Key::D, RIGHT),
];

/// Default gamepad layout (Strawberry's: South = A, East = B).
pub const GAMEPAD_MAP: &[(Button, u16)] = &[
    (Button::South, A),
    (Button::East, B),
    (Button::Select, SELECT),
    (Button::Start, START),
    (Button::DPadUp, UP),
    (Button::DPadDown, DOWN),
    (Button::DPadLeft, LEFT),
    (Button::DPadRight, RIGHT),
];

/// How long SELECT+START must be held to open the pause menu from a pad.
pub const PAD_PAUSE_HOLD: std::time::Duration = std::time::Duration::from_secs(1);

/// The controller route to the pause menu (the Fruit Basket couch convention, shared with
/// Strawberry and ps2emu): the Guide button, or SELECT+START held for [`PAD_PAUSE_HOLD`]. The hold
/// fires once; both buttons must be released before it can fire again. The game still sees them.
#[derive(Debug, Default)]
pub struct PadPause {
    held_since: Option<std::time::Instant>,
    fired: bool,
}

impl PadPause {
    /// `pad_pressed`: pad buttons that went down this frame; `mask`: player 1's NES buttons held
    /// now. True when the pause menu should toggle.
    pub fn update(&mut self, pad_pressed: &[Button], mask: u8, now: std::time::Instant) -> bool {
        let combo = Buttons::SELECT | Buttons::START;
        let mut toggle = pad_pressed.contains(&Button::Mode);
        if mask & combo == combo {
            let since = *self.held_since.get_or_insert(now);
            if !self.fired && now.duration_since(since) >= PAD_PAUSE_HOLD {
                self.fired = true;
                toggle = true;
            }
        } else {
            self.held_since = None;
            self.fired = false;
        }
        toggle
    }
}

/// Drop simultaneous opposite directions (possible when keyboard and pad disagree); real
/// hardware cannot report them and some games misbehave. (The core masks them too.)
pub fn sanitize(mask: u16) -> u16 {
    let mut m = mask & ALL;
    if m & (LEFT | RIGHT) == (LEFT | RIGHT) {
        m &= !(LEFT | RIGHT);
    }
    if m & (UP | DOWN) == (UP | DOWN) {
        m &= !(UP | DOWN);
    }
    m
}

#[cfg(test)]
mod tests {
    #[test]
    fn pad_pause_is_guide_or_a_one_second_select_start_hold() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let combo = Buttons::SELECT | Buttons::START;
        let mut p = super::PadPause::default();
        assert!(p.update(&[Button::Mode], 0, at(0)), "Guide toggles at once");
        assert!(!p.update(&[], 0, at(16)));
        assert!(!p.update(&[], combo, at(100)));
        assert!(!p.update(&[], combo | Buttons::A, at(1099)));
        assert!(p.update(&[], combo, at(1100)), "a 1 s hold fires");
        assert!(!p.update(&[], combo, at(3000)), "once per hold");
        assert!(!p.update(&[], Buttons::START, at(3016)));
        assert!(!p.update(&[], combo, at(3600)));
        assert!(p.update(&[], combo, at(4600)), "release, then hold again");
    }

    use super::*;

    const R: &MenuRoles = &NES_BUTTONS.roles;

    #[test]
    fn the_set_follows_the_core() {
        assert_eq!(NES_BUTTONS.names, &["A", "B", "SELECT", "START", "UP", "DOWN", "LEFT", "RIGHT"]);
        for (n, b) in NES_BUTTONS.names.iter().zip(NES_BUTTONS.bits) {
            assert_eq!(bit(n), *b, "{n}");
        }
        assert!(NES_BUTTONS.bits.iter().enumerate().all(|(i, b)| *b == 1 << i), "report order");
        assert_eq!(bit("nonsense"), 0);
    }

    #[test]
    fn default_maps_match_the_tables() {
        let m = default_keymap();
        assert_eq!(m.key_for(A), Key::Z);
        assert_eq!(m.key_for(B), Key::X);
        assert_eq!(m.key_for(START), Key::Enter);
        assert_eq!(m.key_for(SELECT), Key::RightShift);
        assert_eq!(m.mask(|k| matches!(k, Key::Z | Key::Left)), A | LEFT);
        let p2 = default_keymap_p2();
        assert_eq!(p2.mask(|k| matches!(k, Key::G | Key::W | Key::Key2)), A | UP | START);
        // the two players share no key
        for k in &m.keys {
            assert!(!p2.keys.contains(k), "{k:?} is bound twice");
        }
        let p = default_padmap();
        assert_eq!(p.button_for(A), Button::South);
        assert_eq!(p.button_for(B), Button::East);
        assert_eq!(p.button_for(START), Button::Start);
        assert_eq!(p.mask(|b| matches!(b, Button::South | Button::DPadLeft)), A | LEFT);
        // the menus: A confirms, B backs out, SELECT/START page, START starts
        let acts = crate::ui::input::actions(&m, &[Key::Z, Key::X, Key::RightShift, Key::Enter], &[Key::Up], 0, 0);
        use crate::ui::input::Action::*;
        assert_eq!(acts, vec![Up, Confirm, Back, PrevPage, NextPage, Start]);
    }

    #[test]
    fn stick_mapping() {
        assert_eq!(stick_to_dpad(0.0, 0.0, 0.5, R), 0);
        assert_eq!(stick_to_dpad(1.0, 0.0, 0.5, R), RIGHT);
        assert_eq!(stick_to_dpad(-0.6, 0.9, 0.5, R), LEFT | UP);
        assert_eq!(stick_to_dpad(0.0, -1.0, 0.5, R), DOWN);
    }

    #[test]
    fn sanitize_opposites() {
        assert_eq!(sanitize(LEFT | RIGHT | A), A);
        assert_eq!(sanitize(UP | DOWN | LEFT), LEFT);
        assert_eq!(sanitize(0xFFFF), ALL & !(LEFT | RIGHT | UP | DOWN));
    }
}
