//! Pinned output: xxh3-64 hashes of every screen's render, the in-game overlay, the window's
//! blit paths and the slot file bytes, plus the exact text of `settings.toml`. They guard
//! refactors that must not change a single pixel or byte (as Strawberry's do).
//!
//! Every input is synthetic (no ROM, no `Games/`, no disk paths with a process id) and dates go
//! through [`crate::ui::fmt::test_clock`], so the hashes hold on any host and time zone. A
//! failing pin prints the new hash. Re-pin only after reviewing the PNGs that
//! `CRABAPPLE_PIN_RECORD=1 cargo test -p nes-frontend pinned -- --nocapture` writes to
//! `target/ui-renders/pinned/`, and say why in the commit.

#![cfg(test)]

use crate::config::{SCREEN_H, SCREEN_W};
use crate::overlay::pause::{CheatRow, Entry, Mode, PauseMenu, SlotInfo};
use crate::overlay::{thumb_from_frame, Overlay};
use crate::ui::Canvas;
use std::time::Instant;

/// Unix time "now" for pinned renders: 2026-10-01 12:00:00 UTC.
pub const NOW: i64 = 1_790_856_000;

const PINS: &[(&str, u64)] = &[
    ("bench-idle", 0xC7A45A874E2949E1),
    ("bench-running", 0xAD46BC72E9D9DE9F),
    ("library", 0xDFFB8FE9442C1175),
    ("library-960", 0x17A7EB0D9BCF53B2),
    ("library-empty", 0x2C130AFA83B6560D),
    ("library-empty-nofolder", 0x2EB72C681750E6AF),
    ("library-favourites", 0x850D52628D3DA7FF),
    ("library-favourites-none", 0x893BF23CE521B20E),
    ("library-recent", 0x51501AADFB3AF468),
    ("library-unreadable", 0x46A83938C759280B),
    ("overlay-browse", 0xD65538E7E467DC49),
    ("overlay-cheats", 0xCAA78295D9B24C51),
    ("overlay-cheats-add", 0x21A0EC1793C29010),
    ("overlay-cheats-list", 0xC9E8EDAF71F779C9),
    ("overlay-entry", 0x56151C878F7F5443),
    ("overlay-entry-error", 0xD24C335841383D88),
    ("overlay-entry-name", 0xAA71914901BB6141),
    ("overlay-load", 0x54A219DB6784537F),
    ("overlay-load-p2", 0xF0A84F5E08059376),
    ("overlay-main", 0x5C408D2EA1AABE9B),
    ("overlay-message", 0x28A1B7FA4B5FD00C),
    ("overlay-resume", 0x50743D5676D6985C),
    ("overlay-save", 0xA82B28071CC59116),
    ("overlay-thumb", 0x1CC93BDF2F496946),
    ("overlay-toast", 0xCC07F731C3DF6660),
    ("settings-960-controls", 0x232496D9D5F1C2A2),
    ("settings-960-system", 0x217F224074088E93),
    ("settings-controls", 0xD91932510E12F177),
    ("settings-controls-p2", 0x1668D4FD2054FE12),
    ("settings-rebind", 0x94AD5BC1EDE993E6),
    ("settings-saves", 0xDF8AE775AD4024AC),
    ("settings-system", 0xFF9CA3D0850238D2),
    ("slot-file", 0x58BFE7C4FF3C3E23),
    ("states", 0xDC8021C5E2972048),
    ("states-960", 0x7AF52BC8EDED93D9),
    ("states-dialog", 0x2A573BDD17219A68),
    ("states-scrolled", 0x32CA1F93B96AB6F9),
    ("window-crop-8-7", 0xF2E8F003181A8047),
    ("window-frame-blend", 0x258C9B88C5240AFD),
    ("window-lut", 0xA8F68DBD8AC709F6),
    ("window-ntsc", 0x7BD090606CA52363),
    ("window-ntsc-crop-8-7", 0xC7E1103AE8E1EF90),
    ("window-scale3", 0x10E0CDC7E474FCCE),
    ("window-scanlines", 0xED2CAA8D317E7F77),
];

const RECORD: &str = "CRABAPPLE_PIN_RECORD";

pub fn hash_bytes(b: &[u8]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(b)
}

pub fn canvas_hash(cv: &Canvas) -> u64 {
    hash_bytes(cv.data())
}

/// [`check`] a canvas; in record mode also write it to `target/ui-renders/pinned/<name>.png`.
pub fn check_canvas(name: &str, cv: &Canvas) {
    if std::env::var_os(RECORD).is_some() {
        let d = crate::render_tests::out_dir().join("pinned");
        std::fs::create_dir_all(&d).unwrap();
        cv.save_png(&d.join(format!("{name}.png"))).unwrap();
    }
    check(name, canvas_hash(cv));
}

/// [`check`] a 256x240 frame of texels; in record mode also write it at 4x as a PNG.
pub fn check_frame(name: &str, fb: &[u16]) {
    if std::env::var_os(RECORD).is_some() {
        crate::render_tests::write_frame_png(&format!("pinned/{name}.png"), fb, 4);
    }
    check(name, frame_hash(fb));
}

fn frame_hash(fb: &[u16]) -> u64 {
    hash_bytes(&fb.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>())
}

fn u32_hash(v: &[u32]) -> u64 {
    hash_bytes(&v.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>())
}

/// Fail unless `got` is the pinned hash for `name`. `CRABAPPLE_PIN_RECORD=1` prints every hash
/// as a `PINS` row instead (`--nocapture`), for collecting new pins after review.
pub fn check(name: &str, got: u64) {
    let want = PINS.iter().find(|(n, _)| *n == name).map(|p| p.1);
    if std::env::var_os(RECORD).is_some() {
        println!("PIN (\"{name}\", 0x{got:016X}),{}", if want == Some(got) { "" } else { " // changed" });
        return;
    }
    assert!(
        want == Some(got),
        "pin {name}: got 0x{got:016X}, pinned {}. Review the render before re-pinning in src/pinned.rs",
        want.map_or("nothing".to_string(), |w| format!("0x{w:016X}"))
    );
}

/// A deterministic 256x240 frame of palette indices: hue across, brightness down, a 16 px
/// checkerboard of white, varied by `seed`.
pub fn test_frame(seed: u32) -> Vec<u16> {
    let mut fb = vec![0u16; SCREEN_W * SCREEN_H];
    for y in 0..SCREEN_H {
        for x in 0..SCREEN_W {
            let checker = ((x / 16) + (y / 16) + seed as usize).is_multiple_of(2);
            let hue = 1 + (x * 12 / SCREEN_W) as u16;
            let luma = (y * 4 / SCREEN_H) as u16;
            fb[y * SCREEN_W + x] = if checker { luma << 4 | hue } else { (0x20 + seed as u16 * 5 % 13) & 0x3F };
        }
    }
    fb
}

#[test]
fn pinned_overlay() {
    let base = test_frame(0);
    let mut slots: [Option<SlotInfo>; 8] = Default::default();
    for (i, frames) in [(0usize, 300u32), (1, 900), (2, 1500)] {
        let f = test_frame(i as u32 + 1);
        slots[i] = Some(SlotInfo { thumb: Box::new(thumb_from_frame(&f)), play_secs: frames as u64 / 60, frame: frames as u64, broken: None });
    }
    slots[4] = Some(SlotInfo { broken: Some("version".into()), ..slots[0].clone().unwrap() });
    let now = Instant::now();
    for (name, mode, sel, page) in [
        ("overlay-main", Mode::Main, 1usize, 0usize),
        ("overlay-save", Mode::Save, 1, 0),
        ("overlay-load", Mode::Load, 2, 0),
        ("overlay-load-p2", Mode::Load, 2, 1),
    ] {
        let mut fb = base.clone();
        let mut o = Overlay::new(&mut fb);
        o.dim();
        let menu = PauseMenu { sel, mode, page, slot_sel: 1, ..PauseMenu::new(1) };
        menu.draw(&mut o, &slots, now);
        check_frame(name, &fb);
    }
    // the cheat list (one code off, one that does not parse) and ADD CODE
    let cheats = vec![
        CheatRow { label: "INFINITE LIVES".into(), code: "SXIOPO".into(), on: true, bad: false },
        CheatRow { label: "START ON WORLD 8 AND MORE".into(), code: "91D9:AD".into(), on: false, bad: false },
        CheatRow { label: "SXIOPB".into(), code: "SXIOPB".into(), on: true, bad: true },
    ];
    for (name, mode, cheat_sel, entry) in [
        ("overlay-cheats", Mode::Cheats, 1usize, Entry::default()),
        ("overlay-cheats-add", Mode::Cheats, 0, Entry::default()),
        ("overlay-entry", Mode::Entry, 0, Entry { code: "SXIOPO".into(), ..Default::default() }),
        ("overlay-entry-error", Mode::Entry, 0, Entry { code: "SXIOPB".into(), error: Some("NO B IN GAME GENIE CODES".into()), ..Default::default() }),
        ("overlay-entry-name", Mode::Entry, 0, Entry { code: "SXIOPO".into(), name: "LIVES".into(), naming: true, error: None }),
    ] {
        let mut fb = base.clone();
        let mut o = Overlay::new(&mut fb);
        o.dim();
        let menu = PauseMenu { sel: 3, mode, cheats: cheats.clone(), cheat_sel, entry, ..PauseMenu::new(1) };
        menu.draw(&mut o, &slots, now);
        check_frame(name, &fb);
    }
    // the database's list: the CHEAT LIST row, then the list itself a page in
    let browse: Vec<CheatRow> = ["Slower Running", "Faster Jumps", "Don't Lose Power-Ups When Hit", "Every Power-Up Acts As A Star", "Infinite Lives"]
        .iter()
        .cycle()
        .take(14)
        .enumerate()
        .map(|(i, l)| CheatRow { label: l.to_string(), code: "SXIOPO".into(), on: i == 4 || i == 12, bad: false })
        .collect();
    for (name, mode, cheat_sel, browse_sel) in [("overlay-cheats-list", Mode::Cheats, 1usize, 0usize), ("overlay-browse", Mode::Browse, 1, 12)] {
        let mut fb = base.clone();
        let mut o = Overlay::new(&mut fb);
        o.dim();
        let mut menu = PauseMenu { sel: 3, mode, cheats: cheats.clone(), cheat_sel, browse: browse.clone(), browse_sel, ..PauseMenu::new(1) };
        menu.browse_top = 4;
        menu.draw(&mut o, &slots, now);
        check_frame(name, &fb);
    }
    let mut fb = base.clone();
    Overlay::new(&mut fb).toast("SAVED TO SLOT 2");
    check_frame("overlay-toast", &fb);
    let mut fb = test_frame(2);
    let mut o = Overlay::new(&mut fb);
    o.dim();
    crate::overlay::resume::draw(&mut o);
    check_frame("overlay-resume", &fb);
    let mut fb = base.clone();
    let mut m = PauseMenu::new(1);
    m.show_message("NOTHING IN SLOT 4", now);
    m.draw(&mut Overlay::new(&mut fb), &slots, now);
    check_frame("overlay-message", &fb);
    check("overlay-thumb", frame_hash(&thumb_from_frame(&base)));
}

#[test]
fn pinned_window_blits() {
    use crate::window::{frame_blend, scale_into_at, scanlines, Shape};
    let lut = crate::pixels::lut();
    check("window-lut", u32_hash(lut));
    let fb = test_frame(3);
    let (w, h) = (1280usize, 800usize);
    let mut out = vec![0x141414u32; w * h];
    scale_into_at(&fb, lut, 3, Shape::default(), &mut out, w, 256, 40);
    check("window-scale3", u32_hash(&out));
    scanlines(&mut out, w, 256, 40, 3, 768, 720);
    check("window-scanlines", u32_hash(&out));
    let mut prev = vec![0x00FF00FFu32; w * h];
    frame_blend(&mut out, &mut prev);
    check("window-frame-blend", u32_hash(&out));
    let mut out = vec![0x141414u32; w * h];
    let shape = Shape { crop: true, aspect_8_7: true };
    let (pw, ph) = shape.size_at(3);
    scale_into_at(&fb, lut, 3, shape, &mut out, w, (w as i32 - pw as i32) / 2, (h as i32 - ph as i32) / 2);
    check("window-crop-8-7", u32_hash(&out));
    let mut n = crate::ntsc::Ntsc::new();
    let src = n.render(&fb, 2).to_vec();
    check("window-ntsc", u32_hash(&src));
    let mut out = vec![0x141414u32; w * h];
    crate::window::scale_rgb_into_at(&src, crate::ntsc::OUT_W, 3, shape, &mut out, w, (w as i32 - pw as i32) / 2, (h as i32 - ph as i32) / 2);
    check("window-ntsc-crop-8-7", u32_hash(&out));
}

#[test]
fn pinned_slot_file() {
    let fb = test_frame(5);
    let bytes = crate::glue::NES_SLOTS.encode(27_400, 1_790_000_000, 458, &fb, b"core state body");
    assert_eq!(&bytes[..4], b"NESL");
    // The emulator version string sits at byte 38 and moves header_len (bytes 8..12) with its
    // length; both follow the release, so they are checked here and left out of the hash.
    let name = env!("CARGO_PKG_VERSION").as_bytes();
    assert_eq!(&bytes[36..38], &(name.len() as u16).to_le_bytes());
    assert_eq!(&bytes[38..38 + name.len()], name);
    let header_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(header_len, 38 + name.len() + SCREEN_W * SCREEN_H * 2);
    let mut stable = bytes[..8].to_vec();
    stable.extend_from_slice(&bytes[12..36]);
    stable.extend_from_slice(&bytes[38 + name.len()..]);
    check("slot-file", hash_bytes(&stable));
}

#[test]
fn pinned_settings_file() {
    use crate::settings::Settings;
    use std::path::PathBuf;
    let dir = std::env::temp_dir().join(format!("crabapple-pin-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("in.toml");
    // an unknown key and table survive; a bad value falls back to its default
    std::fs::write(&src, "volume = 99\nfilter = \"scanlines\"\nfuture_key = \"kept\"\n\n[future_table]\nx = 1\n").unwrap();
    let mut s = Settings::load(&src);
    s.library_folders = vec![PathBuf::from("C:/Games"), PathBuf::from("D:/Emulation/NES")];
    s.audio_device = Some("Speakers (Realtek Audio)".into());
    s.window = Some((1280, 800));
    let out = dir.join("settings.toml");
    s.save(&out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(text, SETTINGS_TOML, "settings.toml changed:\n{text}");
}

const SETTINGS_TOML: &str = r#"# Crabapple settings. Edited by the Settings screen; unknown keys are kept.
audio = "on"
audio_device = "Speakers (Realtek Audio)"
autosave_frames = 60
crop_overscan = false
ff_limit = "x4"
filter = "scanlines"
four_score = false
future_key = "kept"
library_folders = [
    "C:/Games",
    "D:/Emulation/NES",
]
library_tab = "all"
pacing = "audio_clocked"
picture = "largest"
pixel_aspect = "square"
resume = "ask"
rewind_seconds = 10
run_ahead = 0
volume = 10
window = [
    1280,
    800,
]
zapper = false

[future_table]
x = 1

[gamepad]
A = "South"
B = "East"
DOWN = "D↓"
LEFT = "D←"
RIGHT = "D→"
SELECT = "Select"
START = "Start"
UP = "D↑"

[hotkeys]
fast_forward = "Tab"

[hotkeys.keys]
bench = "F12"
dump_io = "F10"
frame_step = "N"
load_state = "F3"
pause = "P"
reset = "F4"
rewind = "Bksp"
save_now = "F5"
save_state = "F1"
save_states = "F2"
screenshot = "F11"

[keymap]
A = "Z"
B = "X"
DOWN = "↓"
LEFT = "←"
RIGHT = "→"
SELECT = "R Shift"
START = "Enter"
UP = "↑"

[keymap_p2]
A = "G"
B = "F"
DOWN = "S"
LEFT = "A"
RIGHT = "D"
SELECT = "1"
START = "2"
UP = "W"
"#;
