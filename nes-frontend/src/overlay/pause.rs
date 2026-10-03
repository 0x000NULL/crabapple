//! 02 Paused: the pause menu drawn at native resolution inside the frame (Strawberry's
//! `SCREENS.md`, laid out for 256x240 and clear of the 8-line overscan).
//!
//! Main window at (16, 16) 92x120 with RESUME / SAVE STATE / LOAD STATE / CHEATS / RESET /
//! SETTINGS / BENCH / QUIT; submenu at (116, 16) 124x120 with a 2x2 grid of 32x30 slot
//! thumbnails (pages of four, SELECT/START to turn) or the cheat list; bar at (16, 144) 224x24
//! with the selection's summary and the actions.
//!
//! CHEATS lists the game's codes under an ADD CODE row: A switches one on or off, SELECT (or
//! Delete) twice removes it. ADD CODE types a code, then an optional name, on the keyboard:
//! while typing, letters are text (not menu buttons or hotkeys), Enter goes on, Esc goes back.
//! When the bundled database knows the game, a CHEAT LIST row opens its cheats by name: A
//! switches one on or off (adding it to the game's codes the first time), SELECT/START page.

use super::{font5x5, Overlay, Thumb, THUMB_H, THUMB_W};
use crate::pixels::{DIM, INK, RED};
use crate::ui::fmt::fmt_play;
use crate::ui::input::{Action, UiInput};
use crate::ui::tokens::pixel::MENU_PITCH;
use minifb::Key;
use std::time::{Duration, Instant};

pub const ITEMS: [&str; 8] = ["RESUME", "SAVE STATE", "LOAD STATE", "CHEATS", "RESET", "SETTINGS", "BENCH", "QUIT"];
/// Cheat rows shown at once (the ADD CODE row included), their pitch, and the longest label.
const CHEAT_ROWS: usize = 10;
const CHEAT_PITCH: i32 = 10;
const LABEL_CHARS: usize = 15;
/// The longest code typed (`AAAA?CC:VV`, or a short chain like `0754:00+0756:01`) and name.
const CODE_CHARS: usize = 16;
const NAME_CHARS: usize = LABEL_CHARS;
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
    Cheats,
    /// Typing a new code (then its name).
    Entry,
    /// The database's cheats for this game.
    Browse,
}

/// A cheat as the menu shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheatRow {
    pub label: String,
    pub code: String,
    pub on: bool,
    /// The code does not parse (kept in the file, never applied).
    pub bad: bool,
}

/// The ADD CODE text fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub code: String,
    pub name: String,
    /// The code was accepted; typing the name.
    pub naming: bool,
    pub error: Option<String>,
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
    /// Switch cheat `i` on or off.
    ToggleCheat(usize),
    DeleteCheat(usize),
    /// A code that parses, and its name (may be empty).
    AddCheat(String, String),
    /// Switch database cheat `i` on or off (adding it to the game's codes if it is not there).
    BrowseCheat(usize),
}

#[derive(Clone, Debug)]
pub struct PauseMenu {
    pub sel: usize,
    pub mode: Mode,
    pub page: usize,
    pub slot_sel: usize,
    pub message: Option<(String, Instant)>,
    /// The game's codes; the app refreshes them after every change.
    pub cheats: Vec<CheatRow>,
    /// Cheat-list row: 0 = ADD CODE, i + 1 = `cheats[i]`; and the first row shown.
    pub cheat_sel: usize,
    pub cheat_top: usize,
    /// The row SELECT was pressed on once (a second press deletes it).
    pub delete_armed: Option<usize>,
    pub entry: Entry,
    /// The database's cheats for this game (`on`: in the game's codes and switched on), the
    /// row under the cursor and the first row shown.
    pub browse: Vec<CheatRow>,
    pub browse_sel: usize,
    pub browse_top: usize,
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
        PauseMenu {
            sel: 0,
            mode: Mode::Main,
            page: s / 4,
            slot_sel: s % 4,
            message: None,
            cheats: Vec::new(),
            cheat_sel: 0,
            cheat_top: 0,
            delete_armed: None,
            entry: Entry::default(),
            browse: Vec::new(),
            browse_sel: 0,
            browse_top: 0,
        }
    }

    /// Typing into a text field: keys are text, not buttons or hotkeys.
    pub fn typing(&self) -> bool {
        self.mode == Mode::Entry
    }

    /// Back to the cheat list after an ADD CODE (the new code selected).
    pub fn cheat_added(&mut self) {
        self.mode = Mode::Cheats;
        self.entry = Entry::default();
        self.cheat_sel = self.first_cheat() + self.cheats.len() - 1;
        self.scroll_cheats();
    }

    /// The cheat list's row of `cheats[0]`: after ADD CODE, and CHEAT LIST when there is one.
    fn first_cheat(&self) -> usize {
        if self.browse.is_empty() { 1 } else { 2 }
    }

    fn scroll_cheats(&mut self) {
        let rows = self.first_cheat() + self.cheats.len();
        (self.cheat_sel, self.cheat_top) = scrolled(self.cheat_sel, self.cheat_top, rows);
    }

    fn scroll_browse(&mut self) {
        (self.browse_sel, self.browse_top) = scrolled(self.browse_sel, self.browse_top, self.browse.len().max(1));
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
                        3 => {
                            self.mode = Mode::Cheats;
                            self.delete_armed = None;
                            self.scroll_cheats();
                            Outcome::None
                        }
                        4 => Outcome::Reset,
                        5 => Outcome::Settings,
                        6 => Outcome::Bench,
                        _ => Outcome::Quit,
                    };
                }
                Outcome::None
            }
            Mode::Cheats => self.handle_cheats(input),
            Mode::Entry => self.handle_entry(input),
            Mode::Browse => self.handle_browse(input),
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

    fn handle_cheats(&mut self, input: &UiInput) -> Outcome {
        let first = self.first_cheat();
        let rows = first + self.cheats.len();
        let armed = self.delete_armed.take();
        if input.action(Action::Back) {
            self.mode = Mode::Main;
            return Outcome::None;
        }
        if input.action(Action::Up) {
            self.cheat_sel = (self.cheat_sel + rows - 1) % rows;
        }
        if input.action(Action::Down) {
            self.cheat_sel = (self.cheat_sel + 1) % rows;
        }
        self.scroll_cheats();
        if input.action(Action::Confirm) {
            if self.cheat_sel == 0 {
                self.mode = Mode::Entry;
                self.entry = Entry::default();
                return Outcome::None;
            }
            if self.cheat_sel < first {
                self.mode = Mode::Browse;
                self.scroll_browse();
                return Outcome::None;
            }
            return Outcome::ToggleCheat(self.cheat_sel - first);
        }
        if (input.action(Action::PrevPage) || input.pressed(Key::Delete)) && self.cheat_sel >= first {
            if armed == Some(self.cheat_sel) {
                return Outcome::DeleteCheat(self.cheat_sel - first);
            }
            self.delete_armed = Some(self.cheat_sel);
        }
        Outcome::None
    }

    fn handle_browse(&mut self, input: &UiInput) -> Outcome {
        let rows = self.browse.len().max(1);
        if input.action(Action::Back) {
            self.mode = Mode::Cheats;
            return Outcome::None;
        }
        if input.action(Action::Up) {
            self.browse_sel = (self.browse_sel + rows - 1) % rows;
        }
        if input.action(Action::Down) {
            self.browse_sel = (self.browse_sel + 1) % rows;
        }
        if input.action(Action::PrevPage) {
            self.browse_sel = self.browse_sel.saturating_sub(CHEAT_ROWS);
        }
        if input.action(Action::NextPage) {
            self.browse_sel = (self.browse_sel + CHEAT_ROWS).min(rows - 1);
        }
        self.scroll_browse();
        if input.action(Action::Confirm) && self.browse_sel < self.browse.len() {
            return Outcome::BrowseCheat(self.browse_sel);
        }
        Outcome::None
    }

    fn handle_entry(&mut self, input: &UiInput) -> Outcome {
        // a frame that typed text is text: Z and X are letters here, not A and B
        let typed: Vec<char> = input.chars.iter().copied().filter(|c| !c.is_control()).collect();
        let e = &mut self.entry;
        if !typed.is_empty() {
            e.error = None;
        }
        if e.naming {
            for c in typed {
                if e.name.chars().count() < NAME_CHARS && font5x5::has_glyph(c) {
                    e.name.push(c.to_ascii_uppercase());
                }
            }
        } else {
            for c in typed {
                let c = c.to_ascii_uppercase();
                if e.code.len() < CODE_CHARS && (c.is_ascii_alphanumeric() || c == ':' || c == '?' || c == '+') {
                    e.code.push(c);
                }
            }
        }
        let field = if e.naming { &mut e.name } else { &mut e.code };
        if input.repeated(Key::Backspace) {
            field.pop();
        }
        let no_text = input.chars.is_empty();
        let back = input.pressed(Key::Escape) || (no_text && input.action(Action::Back));
        let go = input.pressed(Key::Enter) || input.pressed(Key::NumPadEnter) || (no_text && input.action(Action::Confirm));
        if back {
            if e.naming {
                e.naming = false;
            } else {
                self.mode = Mode::Cheats;
            }
            return Outcome::None;
        }
        if go {
            if !e.naming {
                match nes_core::Cheat::parse_list(&e.code) {
                    Ok(_) => e.naming = true,
                    Err(err) => e.error = Some(entry_error(&err)),
                }
                return Outcome::None;
            }
            return Outcome::AddCheat(e.code.clone(), e.name.clone());
        }
        Outcome::None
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

        if self.mode == Mode::Cheats {
            self.draw_cheats(o);
        }
        if self.mode == Mode::Entry {
            self.draw_entry(o);
        }
        if self.mode == Mode::Browse {
            self.draw_browse(o);
        }
        // slot submenu
        if matches!(self.mode, Mode::Save | Mode::Load) {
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
            Mode::Browse => {
                let right_text = "A ON/OFF  B BACK";
                if let Some(c) = self.browse.get(self.browse_sel) {
                    let room = ((right - bx - font5x5::width(right_text)) / font5x5::ADVANCE - 2).max(0) as usize;
                    o.text(bx, ty, &clip_label(&c.label, room), INK);
                }
                o.text(right - font5x5::width(right_text), ty, "A ON/OFF", RED);
                o.text_right(right, ty, "B BACK", INK);
            }
            Mode::Cheats => {
                let first = self.first_cheat();
                let on = self.cheats.iter().filter(|c| c.on && !c.bad).count();
                let (left, verb) = match self.cheat_sel.checked_sub(first).and_then(|i| self.cheats.get(i)) {
                    None if self.cheat_sel == 1 && first == 2 => (format!("{} KNOWN CHEATS", self.browse.len()), "A OPEN"),
                    None => (format!("CHEATS · {on} ON"), "A ADD"),
                    Some(c) if c.bad => (format!("{} BAD CODE", c.code), "A TOGGLE"),
                    Some(c) => (format!("{} {}", c.code, if c.on { "ON" } else { "OFF" }), "A TOGGLE"),
                };
                o.text(bx, ty, &left, INK);
                if self.delete_armed.is_some() {
                    o.text_right(right, ty, "SELECT AGAIN: DELETE", RED);
                } else if self.cheat_sel < first {
                    let all = format!("{verb}  B BACK");
                    o.text(right - font5x5::width(&all), ty, verb, RED);
                    o.text_right(right, ty, "B BACK", INK);
                } else {
                    let all = format!("{verb}  SEL DELETE");
                    o.text(right - font5x5::width(&all), ty, verb, RED);
                    o.text_right(right, ty, "SEL DELETE", INK);
                }
            }
            Mode::Entry => {
                match &self.entry.error {
                    Some(err) => {
                        o.text(bx, ty, err, RED);
                    }
                    None => {
                        o.text_right(right, ty, "ENTER OK  ESC BACK", INK);
                    }
                }
            }
        }
    }

    fn draw_cheats(&self, o: &mut Overlay) {
        let (sx, sy) = o.window(SUB.0, SUB.1, SUB.2, SUB.3);
        o.text(sx, sy, "CHEATS", INK);
        let first = self.first_cheat();
        let rows = first + self.cheats.len();
        if rows > CHEAT_ROWS {
            let pos = format!("{}/{}", (self.cheat_sel + 1).saturating_sub(first), self.cheats.len());
            o.text_right(sx + SUB.2 - 14, sy, &pos, DIM);
        }
        for (k, row) in (self.cheat_top..rows.min(self.cheat_top + CHEAT_ROWS)).enumerate() {
            let y = sy + 12 + k as i32 * CHEAT_PITCH;
            let selected = row == self.cheat_sel;
            if selected {
                o.cursor(sx, y + 2, RED);
            }
            if row < first {
                let ink = if selected { RED } else { INK };
                let (mark, text) = if row == 0 { ("+", "ADD CODE".to_string()) } else { ("*", format!("CHEAT LIST ({})", self.browse.len())) };
                o.text(sx + 8, y, mark, ink);
                o.text(sx + 17, y, &text, ink);
                continue;
            }
            let c = &self.cheats[row - first];
            let ink = if selected { RED } else if c.bad { DIM } else { INK };
            // a 5x5 box: filled when on, a question mark for a code that does not parse
            if c.bad {
                o.text(sx + 8, y, "?", ink);
            } else if c.on {
                o.fill(sx + 8, y, 5, 5, ink);
            } else {
                o.rect(sx + 8, y, 5, 5, ink);
            }
            o.text(sx + 17, y, &clip_label(&c.label, LABEL_CHARS), ink);
        }
    }

    fn draw_browse(&self, o: &mut Overlay) {
        let (sx, sy) = o.window(SUB.0, SUB.1, SUB.2, SUB.3);
        o.text(sx, sy, "CHEAT LIST", INK);
        if !self.browse.is_empty() {
            let pos = format!("{}/{}", self.browse_sel + 1, self.browse.len());
            o.text_right(sx + SUB.2 - 14, sy, &pos, DIM);
        }
        for (k, i) in (self.browse_top..self.browse.len().min(self.browse_top + CHEAT_ROWS)).enumerate() {
            let y = sy + 12 + k as i32 * CHEAT_PITCH;
            let c = &self.browse[i];
            let selected = i == self.browse_sel;
            let ink = if selected { RED } else { INK };
            if selected {
                o.cursor(sx, y + 2, RED);
            }
            if c.on {
                o.fill(sx + 8, y, 5, 5, ink);
            } else {
                o.rect(sx + 8, y, 5, 5, ink);
            }
            o.text(sx + 17, y, &clip_label(&c.label, LABEL_CHARS), ink);
        }
    }

    fn draw_entry(&self, o: &mut Overlay) {
        let (sx, sy) = o.window(SUB.0, SUB.1, SUB.2, SUB.3);
        let e = &self.entry;
        let w = SUB.2 - 14;
        let field = |o: &mut Overlay, y: i32, text: &str, live: bool| {
            o.rect(sx, y, w, 13, if live { RED } else { INK });
            let shown = if live { format!("{text}_") } else { text.to_string() };
            o.text(sx + 4, y + 4, &shown, if live { RED } else { INK });
        };
        o.text(sx, sy, "ADD CODE", INK);
        field(o, sy + 10, &e.code, !e.naming);
        if e.naming {
            o.text(sx, sy + 32, "NAME (OPTIONAL)", INK);
            field(o, sy + 42, &e.name, true);
        } else {
            // 18 characters fit the window
            for (i, line) in ["GAME GENIE CODE:", "6 OR 8 LETTERS.", "OR HEX AAAA:VV", "OR AAAA?CC:VV"].iter().enumerate() {
                o.text(sx, sy + 32 + i as i32 * 9, line, DIM);
            }
        }
    }
}

/// `label` in at most `n` characters the font can draw (an ellipsis when cut).
fn clip_label(label: &str, n: usize) -> String {
    let drawable: String = label.chars().map(|c| if font5x5::has_glyph(c) { c } else { '?' }).collect();
    if drawable.chars().count() > n {
        drawable.chars().take(n.saturating_sub(1)).chain(['…']).collect()
    } else {
        drawable
    }
}

/// The cursor row `sel` kept inside `rows`, and the first row shown so it stays in view.
fn scrolled(sel: usize, top: usize, rows: usize) -> (usize, usize) {
    let sel = sel.min(rows.saturating_sub(1));
    let mut top = top;
    if sel < top {
        top = sel;
    } else if sel >= top + CHEAT_ROWS {
        top = sel + 1 - CHEAT_ROWS;
    }
    (sel, top.min(rows.saturating_sub(CHEAT_ROWS)))
}

/// A parse error, short enough for the bar.
fn entry_error(e: &nes_core::CheatError) -> String {
    match e {
        nes_core::CheatError::Format => "6 OR 8 LETTERS, OR AAAA:VV".into(),
        nes_core::CheatError::Letter(c) => format!("NO {} IN GAME GENIE CODES", c.to_ascii_uppercase()),
        nes_core::CheatError::Address(a) => format!("{a:04X} IS A REGISTER"),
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
        assert_eq!(m.sel, 7, "wraps to QUIT");
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Quit);
        m.sel = 0;
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Resume);
        assert_eq!(m.handle(&input(&[Action::Back]), &s, now), Outcome::Resume);
        m.sel = 4;
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Reset);
        m.sel = 5;
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::Settings);
        m.sel = 6;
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

    fn row(label: &str, on: bool) -> CheatRow {
        CheatRow { label: label.into(), code: "SXIOPO".into(), on, bad: false }
    }

    fn typed(text: &str) -> UiInput {
        UiInput { chars: text.chars().collect(), ..Default::default() }
    }

    fn key(k: Key) -> UiInput {
        UiInput { pressed: vec![k], repeated: vec![k], ..Default::default() }
    }

    #[test]
    fn cheat_list_toggles_deletes_twice_and_scrolls() {
        let now = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(1);
        m.cheats = (0..12).map(|i| row(&format!("C{i}"), true)).collect();
        m.sel = 3;
        m.handle(&input(&[Action::Confirm]), &s, now);
        assert_eq!(m.mode, Mode::Cheats);
        assert_eq!(m.cheat_sel, 0, "ADD CODE first");
        m.handle(&input(&[Action::Down]), &s, now);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::ToggleCheat(0));
        assert_eq!(m.handle(&input(&[Action::PrevPage]), &s, now), Outcome::None, "SELECT arms");
        assert_eq!(m.delete_armed, Some(1));
        assert_eq!(m.handle(&input(&[Action::PrevPage]), &s, now), Outcome::DeleteCheat(0), "SELECT again deletes");
        m.handle(&input(&[Action::PrevPage]), &s, now);
        m.handle(&input(&[Action::Down]), &s, now);
        assert_eq!(m.delete_armed, None, "moving disarms");
        assert_eq!(m.handle(&key(Key::Delete), &s, now), Outcome::None);
        assert_eq!(m.handle(&key(Key::Delete), &s, now), Outcome::DeleteCheat(1), "Delete twice too");
        m.handle(&input(&[Action::Up]), &s, now);
        m.handle(&input(&[Action::Up]), &s, now);
        m.handle(&input(&[Action::Up]), &s, now);
        assert_eq!((m.cheat_sel, m.cheat_top), (12, 3), "wraps to the last row and scrolls to it");
        assert_eq!(m.handle(&input(&[Action::Back]), &s, now), Outcome::None);
        assert_eq!(m.mode, Mode::Main);
    }

    #[test]
    fn the_cheat_list_opens_pages_and_switches() {
        let now = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(1);
        m.cheats = vec![row("MINE", true)];
        m.browse = (0..25).map(|i| row(&format!("DB {i}"), i == 3)).collect();
        m.mode = Mode::Cheats;
        m.handle(&input(&[Action::Down]), &s, now);
        assert_eq!(m.cheat_sel, 1, "CHEAT LIST sits under ADD CODE");
        assert_eq!(m.handle(&input(&[Action::PrevPage]), &s, now), Outcome::None, "and cannot be deleted");
        assert_eq!(m.delete_armed, None);
        m.handle(&input(&[Action::Confirm]), &s, now);
        assert_eq!(m.mode, Mode::Browse);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::BrowseCheat(0));
        m.handle(&input(&[Action::NextPage]), &s, now);
        m.handle(&input(&[Action::NextPage]), &s, now);
        m.handle(&input(&[Action::NextPage]), &s, now);
        assert_eq!((m.browse_sel, m.browse_top), (24, 15), "START pages down to the last");
        m.handle(&input(&[Action::Down]), &s, now);
        assert_eq!((m.browse_sel, m.browse_top), (0, 0), "and wraps");
        m.handle(&input(&[Action::PrevPage]), &s, now);
        assert_eq!(m.browse_sel, 0);
        m.handle(&input(&[Action::Back]), &s, now);
        assert_eq!(m.mode, Mode::Cheats);
        m.handle(&input(&[Action::Down]), &s, now);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::ToggleCheat(0), "the game's own codes follow");
        m.handle(&input(&[Action::PrevPage]), &s, now);
        assert_eq!(m.handle(&input(&[Action::PrevPage]), &s, now), Outcome::DeleteCheat(0));
        m.cheats.push(row("ADDED", true));
        m.cheat_added();
        assert_eq!(m.cheat_sel, 3, "the new code selected, past CHEAT LIST");
    }

    #[test]
    fn add_code_types_letters_not_buttons() {
        let now = Instant::now();
        let s = slots();
        let mut m = PauseMenu::new(1);
        m.mode = Mode::Cheats;
        m.handle(&input(&[Action::Confirm]), &s, now);
        assert!(m.typing());
        // Z and X are A and B on the keyboard: typed, they are letters
        let zx = UiInput { chars: vec!['z', 'x'], actions: vec![Action::Confirm, Action::Back], ..Default::default() };
        assert_eq!(m.handle(&zx, &s, now), Outcome::None);
        assert_eq!((m.mode, m.entry.code.as_str()), (Mode::Entry, "ZX"));
        m.handle(&key(Key::Backspace), &s, now);
        m.handle(&key(Key::Backspace), &s, now);
        m.handle(&typed("sxio-pb"), &s, now);
        assert_eq!(m.entry.code, "SXIOPB", "dashes dropped");
        m.handle(&key(Key::Enter), &s, now);
        assert_eq!(m.entry.error.as_deref(), Some("NO B IN GAME GENIE CODES"));
        assert!(!m.entry.naming);
        m.handle(&key(Key::Backspace), &s, now);
        m.handle(&typed("o"), &s, now);
        assert!(m.entry.error.is_none(), "typing clears the error");
        m.handle(&key(Key::Enter), &s, now);
        assert!(m.entry.naming);
        m.handle(&typed("Lives forever and ever"), &s, now);
        assert_eq!(m.entry.name, "LIVES FOREVER A", "capped at a row's width");
        m.handle(&key(Key::Escape), &s, now);
        assert!(!m.entry.naming, "Esc steps back to the code");
        m.handle(&input(&[Action::Confirm]), &s, now);
        assert_eq!(m.handle(&input(&[Action::Confirm]), &s, now), Outcome::AddCheat("SXIOPO".into(), "LIVES FOREVER A".into()), "a pad's A goes on");
        m.cheats.push(row("LIVES FOREVER A", true));
        m.cheat_added();
        assert_eq!((m.mode, m.cheat_sel), (Mode::Cheats, 1), "the new code selected");
        m.handle(&input(&[Action::Confirm]), &s, now);
        m.handle(&key(Key::Escape), &s, now);
        assert_eq!(m.mode, Mode::Cheats, "Esc leaves ADD CODE");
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
        let cheats: Vec<CheatRow> = (0..14).map(|i| row(&format!("A RATHER LONG CHEAT NAME {i}"), i % 3 != 0)).collect();
        let browse: Vec<CheatRow> = (0..30).map(|i| row(&format!("Infinite lives for player {i} — ünicode"), i % 2 == 0)).collect();
        for mode in [Mode::Main, Mode::Save, Mode::Load, Mode::Cheats, Mode::Entry, Mode::Browse] {
            for page in 0..2 {
                let mut fb = vec![0x30u16; SCREEN_W * SCREEN_H];
                let entry = Entry { code: "AAAA?CC:VV".into(), name: "WWWWWWWWWWWWWWW".into(), naming: page == 1, error: None };
                let mut m = PauseMenu { sel: 1, mode, page, slot_sel: 0, cheats: cheats.clone(), cheat_sel: 13 * page, entry, ..PauseMenu::new(1) };
                m.browse = if page == 1 { browse.clone() } else { Vec::new() };
                m.browse_sel = 29 * page;
                m.scroll_cheats();
                m.scroll_browse();
                let mut o = Overlay::new(&mut fb);
                o.dim();
                m.draw(&mut o, &s, now);
                assert!(fb.contains(&RED));
                // nothing but the dimmed game in the overscan rows and the right margin
                let dimmed = crate::pixels::dim(0x30);
                for y in (0..OVERSCAN + 8).chain(SCREEN_H - OVERSCAN - 8..SCREEN_H) {
                    assert!(fb[y * SCREEN_W..(y + 1) * SCREEN_W].iter().all(|p| *p == dimmed), "row {y}");
                }
            }
        }
        // the cheat page's text stays inside its window
        let inner = (SUB.2 - 14) / font5x5::ADVANCE;
        assert!(LABEL_CHARS as i32 + 3 <= inner && CODE_CHARS as i32 + 1 <= inner);
        // every window fits the frame
        for (x, y, w, h) in [MAIN, SUB, BAR] {
            assert!(x >= 8 && y >= 16 && x + w <= SCREEN_W as i32 - 8 && y + h <= (SCREEN_H - OVERSCAN) as i32 - 8);
        }
    }
}
