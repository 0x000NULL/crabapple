//! 02 Paused: the pause menu drawn at native resolution inside the frame (Strawberry's
//! `SCREENS.md`, laid out for 256x240 and clear of the 8-line overscan).
//!
//! Main window at (16, 16) 92x120 with RESUME / SAVE STATE / LOAD STATE / RESET / SETTINGS /
//! BENCH / QUIT; submenu at (116, 16) 124x120 with a 2x2 grid of 32x30 slot thumbnails (pages of
//! four, SELECT/START to turn); bar at (16, 144) 224x24 with the selected slot's summary and the
//! two actions.

use super::{font5x5, Overlay, Thumb, THUMB_H, THUMB_W};
use crate::pixels::{DIM, INK, RED};
use crate::ui::fmt::fmt_play;
use crate::ui::input::{Action, UiInput};
use crate::ui::tokens::pixel::MENU_PITCH;
use std::time::{Duration, Instant};

pub const ITEMS: [&str; 7] = ["RESUME", "SAVE STATE", "LOAD STATE", "RESET", "SETTINGS", "BENCH", "QUIT"];
pub const MESSAGE_TIME: Duration = Duration::from_millis(1500);

/// Window geometry in native pixels: (x, y, w, h).
pub const MAIN: (i32, i32, i32, i32) = (16, 16, 92, 120);
pub const SUB: (i32, i32, i32, i32) = (116, 16, 124, 120);
pub const BAR: (i32, i32, i32, i32) = (16, 144, 224, 24);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Main,
    Save,
    Load,
}

/// What the pause menu knows about a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub thumb: Box<Thumb>,
    pub play_secs: u64,
    pub frame: u64,
    /// `Some(reason)` when the file exists but cannot be loaded.
    pub broken: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Resume,
    SaveSlot(u8),
    LoadSlot(u8),
    /// Press the console's reset button.
    Reset,
    Settings,
    Bench,
    Quit,
}

#[derive(Clone, Debug)]
pub struct PauseMenu {
    pub sel: usize,
    pub mode: Mode,
    pub page: usize,
    pub slot_sel: usize,
    pub message: Option<(String, Instant)>,
}

impl Default for PauseMenu {
    fn default() -> Self {
        Self::new(0)
    }
}

impl PauseMenu {
    /// `slot` is the current slot (1..=8): the submenu opens on it.
    pub fn new(slot: u8) -> Self {
        let s = (slot.max(1) - 1) as usize;
        PauseMenu { sel: 0, mode: Mode::Main, page: s / 4, slot_sel: s % 4, message: None }
    }

    /// Slot number (1..=8) under the cursor.
    pub fn slot(&self) -> u8 {
        (self.page * 4 + self.slot_sel) as u8 + 1
    }

    pub fn show_message(&mut self, text: impl Into<String>, now: Instant) {
        self.message = Some((font5x5::truncate(&text.into()), now));
    }

    /// React to this frame's input. `slots[i]` describes slot i+1.
    pub fn handle(&mut self, input: &UiInput, slots: &[Option<SlotInfo>; 8], now: Instant) -> Outcome {
        if let Some((_, t)) = self.message {
            if now.duration_since(t) >= MESSAGE_TIME {
                self.message = None;
            }
        }
        match self.mode {
            Mode::Main => {
                if input.action(Action::Up) {
                    self.sel = (self.sel + ITEMS.len() - 1) % ITEMS.len();
                }
                if input.action(Action::Down) {
                    self.sel = (self.sel + 1) % ITEMS.len();
                }
                if input.action(Action::Back) {
                    return Outcome::Resume;
                }
                if input.action(Action::Confirm) || input.action(Action::Start) {
                    return match self.sel {
                        0 => Outcome::Resume,
                        1 => {
                            self.mode = Mode::Save;
                            Outcome::None
                        }
                        2 => {
                            self.mode = Mode::Load;
                            Outcome::None
                        }
                        3 => Outcome::Reset,
                        4 => Outcome::Settings,
                        5 => Outcome::Bench,
                        _ => Outcome::Quit,
                    };
                }
                Outcome::None
            }
            Mode::Save | Mode::Load => {
                if input.action(Action::Back) {
                    self.mode = Mode::Main;
                    return Outcome::None;
                }
                if input.action(Action::PrevPage) {
                    self.page = (self.page + 1) % 2;
                }
                if input.action(Action::NextPage) {
                    self.page = (self.page + 1) % 2;
                }
                if input.action(Action::Left) || input.action(Action::Right) {
                    self.slot_sel ^= 1;
                }
                if input.action(Action::Up) || input.action(Action::Down) {
                    self.slot_sel ^= 2;
                }
                if input.action(Action::Confirm) {
                    let n = self.slot();
                    let info = &slots[n as usize - 1];
                    return match self.mode {
                        Mode::Save => Outcome::SaveSlot(n),
                        _ => match info {
                            Some(i) if i.broken.is_none() => Outcome::LoadSlot(n),
                            _ => Outcome::None,
                        },
                    };
                }
                Outcome::None
            }
        }
    }

    /// Draw the menu over an already dimmed frame.
    pub fn draw(&self, o: &mut Overlay, slots: &[Option<SlotInfo>; 8], now: Instant) {
        // main window
        let (mx, my) = o.window(MAIN.0, MAIN.1, MAIN.2, MAIN.3);
        for (i, item) in ITEMS.iter().enumerate() {
            let y = my + 4 + i as i32 * MENU_PITCH;
            let selected = i == self.sel && self.mode == Mode::Main;
            let dimmed = self.mode != Mode::Main;
            let c = if selected {
                RED
            } else if dimmed {
                DIM
            } else {
                INK
            };
            if selected {
                o.cursor(mx, y + 2, RED);
            }
            o.text(mx + 8, y, item, c);
        }

        // slot submenu
        if self.mode != Mode::Main {
            let (sx, sy) = o.window(SUB.0, SUB.1, SUB.2, SUB.3);
            let title = if self.mode == Mode::Save { "SAVE TO SLOT" } else { "LOAD SLOT" };
            o.text(sx, sy, title, INK);
            for k in 0..4 {
                let idx = self.page * 4 + k;
                let n = idx + 1;
                let col = (k % 2) as i32;
                let row = (k / 2) as i32;
                let tx = sx + 1 + col * (THUMB_W as i32 + 24);
                let ty = sy + 11 + row * (THUMB_H as i32 + 16);
                let selected = k == self.slot_sel;
                let label_c = if selected { RED } else { INK };
                match &slots[idx] {
                    Some(info) => {
                        o.thumb(tx, ty, &info.thumb, selected);
                        o.text(tx, ty + THUMB_H as i32 + 3, &n.to_string(), label_c);
                        let t = if info.broken.is_some() { "BROKEN".to_string() } else { fmt_play(info.play_secs) };
                        o.text_right(tx + THUMB_W as i32 + 16, ty + THUMB_H as i32 + 3, &t, label_c);
                    }
                    None => {
                        o.thumb_empty(tx, ty, selected);
                        o.text(tx, ty + THUMB_H as i32 + 3, &n.to_string(), label_c);
                    }
                }
            }
            // page marker
            let pm = if self.page == 0 { "1-4 ▸" } else { "◂ 5-8" };
            o.text_right(sx + SUB.2 - 14, sy, pm, DIM);
        }

        // bar
        let (bx, by) = o.window(BAR.0, BAR.1, BAR.2, BAR.3);
        let right = bx + BAR.2 - 14;
        let ty = by + 1;
        if let Some((msg, t)) = &self.message {
            if now.duration_since(*t) < MESSAGE_TIME {
                o.text(bx, ty, msg, RED);
                return;
            }
        }
        match self.mode {
            Mode::Main => {
                o.text(bx, ty, "PAUSED", INK);
                o.text_right(right, ty, "A SELECT  B RESUME", INK);
            }
            Mode::Save | Mode::Load => {
                let n = self.slot();
                let summary = match &slots[n as usize - 1] {
                    Some(i) if i.broken.is_some() => format!("SLOT {n} · CAN'T LOAD"),
                    Some(i) => format!("SLOT {n} · {}", fmt_play(i.play_secs)),
                    None => format!("SLOT {n} · EMPTY"),
                };
                o.text(bx, ty, &summary, INK);
                let verb = match (self.mode, &slots[n as usize - 1]) {
                    (Mode::Save, Some(_)) => "OVERWRITE",
                    (Mode::Save, None) => "SAVE",
                    (Mode::Load, Some(i)) if i.broken.is_none() => "LOAD",
                    _ => "",
                };
                let all = if verb.is_empty() { "B BACK".to_string() } else { format!("A {verb}  B BACK") };
                let x = right - font5x5::width(&all);
                if !verb.is_empty() {
                    o.text(x, ty, &format!("A {verb}"), RED);
                }
                o.text_right(right, ty, "B BACK", INK);
            }
        }
    }
}

/// The pause menu's view of a game's slots.
pub fn slot_infos(set: &crate::slots::SlotSet) -> [Option<SlotInfo>; 8] {
    let mut out: [Option<SlotInfo>; 8] = Default::default();
    for (i, s) in set.slots.iter().enumerate().take(8) {
        out[i] = s.as_ref().map(|m| SlotInfo {
            thumb: Box::new(crate::overlay::thumb_from_frame(&m.frame_full[..])),
            play_secs: m.play_secs,
            frame: m.frame,
            broken: m.broken.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{OVERSCAN, SCREEN_H, SCREEN_W};

    fn input(acts: &[Action]) -> UiInput {
        UiInput { actions: acts.to_vec(), ..Default::default() }
    }

    fn slots() -> [Option<SlotInfo>; 8] {
        let mut s: [Option<SlotInfo>; 8] = Default::default();
        let info = |secs| SlotInfo { thumb: Box::new([0u16; THUMB_W * THUMB_H]), play_secs: secs, frame: 0, broken: None };
        s[0] = Some(info(30));
        s[1] = Some(info(200));
        s[4] = Some(SlotInfo { broken: Some("version".into()), ..info(5) });
        s
    }

    #[test]
    fn main_menu_navigation_wraps_and_selects() {
        let now = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(1);
        assert_eq!(m.handle(&input(&[Action::Up]), &s, now), Outcome::None);
        assert_eq!(m.sel, 6, "wraps to QUIT");
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Quit);
        m.sel = 0;
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Resume);
        assert_eq!(m.handle(&input(&[Action::Back]), &s, now), Outcome::Resume);
        m.sel = 3;
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Reset);
        m.sel = 4;
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Settings);
        m.sel = 5;
        assert_eq!(m.handle(&input(&[Action::Start]), &s, now), Outcome::Bench, "START selects too");
    }

    #[test]
    fn save_submenu_pages_and_confirms() {
        let now = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(2);
        assert_eq!((m.page, m.slot_sel, m.slot()), (0, 1, 2));
        m.sel = 1;
        m.handle(&input(&[Action::Confirm]), &s, now);
        assert_eq!(m.mode, Mode::Save);
        m.handle(&input(&[Action::Down]), &s, now);
        assert_eq!(m.slot(), 4);
        m.handle(&input(&[Action::Left]), &s, now);
        assert_eq!(m.slot(), 3);
        // START turns the page here (the menus' next_page role), it does not confirm
        assert_eq!(m.handle(&input(&[Action::NextPage, Action::Start]), &s, now), Outcome::None);
        assert_eq!(m.slot(), 7);
        m.handle(&input(&[Action::PrevPage]), &s, now);
        assert_eq!(m.slot(), 3);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::SaveSlot(3));
        assert_eq!(m.handle(&input(&[Action::Back]), &s, now), Outcome::None);
        assert_eq!(m.mode, Mode::Main);
    }

    #[test]
    fn load_refuses_empty_and_broken_slots() {
        let now = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(1);
        m.sel = 2;
        m.handle(&input(&[Action::Confirm]), &s, now);
        assert_eq!(m.mode, Mode::Load);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::LoadSlot(1));
        m.handle(&input(&[Action::Down]), &s, now); // slot 3: empty
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::None);
        m.handle(&input(&[Action::NextPage]), &s, now); // slot 7
        m.handle(&input(&[Action::Up]), &s, now); // slot 5: broken
        assert_eq!(m.slot(), 5);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::None);
    }

    #[test]
    fn message_expires_after_a_second_and_a_half() {
        let t0 = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(1);
        m.show_message("SAVED TO SLOT 2", t0);
        m.handle(&input(&[]), &s, t0 + Duration::from_millis(1000));
        assert!(m.message.is_some());
        m.handle(&input(&[]), &s, t0 + Duration::from_millis(1600));
        assert!(m.message.is_none());
    }

    #[test]
    fn draws_every_mode_inside_the_safe_area() {
        let now = Instant::now();
        let s = slots();
        for mode in [Mode::Main, Mode::Save, Mode::Load] {
            for page in 0..2 {
                let mut fb = vec![0x30u16; SCREEN_W * SCREEN_H];
                let m = PauseMenu { sel: 1, mode, page, slot_sel: 0, message: None };
                let mut o = Overlay::new(&mut fb);
                o.dim();
                m.draw(&mut o, &s, now);
                assert!(fb.iter().any(|p| *p == RED));
                // nothing but the dimmed game in the overscan rows and the right margin
                let dimmed = crate::pixels::dim(0x30);
                for y in (0..OVERSCAN + 8).chain(SCREEN_H - OVERSCAN - 8..SCREEN_H) {
                    assert!(fb[y * SCREEN_W..(y + 1) * SCREEN_W].iter().all(|p| *p == dimmed), "row {y}");
                }
            }
        }
        // every window fits the frame
        for (x, y, w, h) in [MAIN, SUB, BAR] {
            assert!(x >= 8 && y >= 16 && x + w <= SCREEN_W as i32 - 8 && y + h <= (SCREEN_H - OVERSCAN) as i32 - 8);
        }
    }
}
