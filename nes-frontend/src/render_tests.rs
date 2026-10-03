//! Visual review renders: `cargo test -p nes-frontend --release -- --ignored render_` writes
//! PNGs under `target/ui-renders/` to compare with Strawberry's `docs/gui/mockups/` by eye.
//!
//! Screens that need a game use the ROM in `NES_ROM` when set (any ROM works); otherwise a
//! synthetic test pattern stands in for the frame.

#![cfg(test)]

use crate::config::{SCREEN_H, SCREEN_W};
use crate::overlay::pause::{Mode, PauseMenu, SlotInfo};
use crate::overlay::{thumb_from_frame, Overlay};
use nes_core::Nes;
use std::path::PathBuf;
use std::time::Instant;

pub fn out_dir() -> PathBuf {
    let d = nes_test::repo_root().join("target").join("ui-renders");
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A machine to look at: the ROM from `NES_ROM` run for `frames`, or the loop test cart.
pub fn sample_machine(frames: u32) -> Nes {
    if let Ok(p) = std::env::var("NES_ROM") {
        if let Ok(mut nes) = nes_test::build_nes(std::path::Path::new(&p), None) {
            for _ in 0..frames {
                nes.run_frame();
                nes.bus.apu.samples.clear();
            }
            return nes;
        }
    }
    let mut nes = Nes::new(&crate::glue::tests::test_rom(false), nes_core::Options::default()).unwrap();
    nes.bus.ppu.fb.copy_from_slice(&crate::pinned::test_frame(1));
    nes
}

/// A frame to draw over: the ROM from `NES_ROM` run for `frames`, or a test pattern.
pub fn sample_frame(frames: u32) -> Vec<u16> {
    if std::env::var("NES_ROM").is_ok() {
        return sample_machine(frames).framebuffer().to_vec();
    }
    crate::pinned::test_frame(frames % 7)
}

/// Write a 256x240 frame of texels as a PNG at an integer scale (`name` is relative to
/// `out_dir()`).
pub fn write_frame_png(name: &str, fb: &[u16], scale: usize) {
    let (w, h) = (SCREEN_W * scale, SCREEN_H * scale);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            rgb.extend_from_slice(&crate::pixels::rgb(fb[(y / scale) * SCREEN_W + x / scale]));
        }
    }
    let path = out_dir().join(name);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    let file = std::fs::File::create(&path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    println!("wrote {}", path.display());
}

#[test]
#[ignore]
fn render_paused_overlay() {
    let base = sample_frame(600);
    let mut slots: [Option<SlotInfo>; 8] = Default::default();
    for (i, frames) in [(0usize, 300u32), (1, 900), (2, 1500)] {
        let f = sample_frame(frames);
        slots[i] = Some(SlotInfo { thumb: Box::new(thumb_from_frame(&f)), play_secs: frames as u64 / 60, frame: frames as u64, broken: None });
    }
    for (name, mode, sel) in [("02-paused-main.png", Mode::Main, 1usize), ("02-paused-save.png", Mode::Save, 1), ("02-paused-load.png", Mode::Load, 2)] {
        let mut fb = base.clone();
        let mut o = Overlay::new(&mut fb);
        o.dim();
        let menu = PauseMenu { sel, mode, page: 0, slot_sel: 1, ..PauseMenu::new(1) };
        menu.draw(&mut o, &slots, Instant::now());
        write_frame_png(name, &fb, 4);
    }
    let mut fb = base.clone();
    Overlay::new(&mut fb).toast("SAVED TO SLOT 2");
    write_frame_png("02-toast.png", &fb, 4);
}

/// The NTSC filter next to the plain picture, both at 3x 8:7 (`NES_ROM`, or the test pattern).
#[test]
#[ignore]
fn render_ntsc_filter() {
    use crate::window::{scale_into_at, scale_rgb_into_at, Shape};
    let nes = sample_machine(200);
    let fb = nes.framebuffer();
    let shape = Shape { crop: false, aspect_8_7: true };
    let (pw, ph) = shape.size_at(3);
    let (w, h) = (pw as usize * 2 + 16, ph as usize);
    let mut out = vec![0x141414u32; w * h];
    scale_into_at(fb, crate::pixels::lut(), 3, shape, &mut out, w, 0, 0);
    let mut n = crate::ntsc::Ntsc::new();
    let t = Instant::now();
    let src = n.render(fb, nes.video_phase()).to_vec();
    println!("ntsc decode: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    scale_rgb_into_at(&src, crate::ntsc::OUT_W, 3, shape, &mut out, w, pw as i32 + 16, 0);
    let rgb: Vec<u8> = out.iter().flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8]).collect();
    let path = out_dir().join("ntsc-filter.png");
    let file = std::fs::File::create(&path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    println!("wrote {}", path.display());
}
