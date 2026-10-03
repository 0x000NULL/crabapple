//! NTSC composite filter: the picture as a TV decoded the 2C02's video signal (nesdev wiki "NTSC
//! video"), not the clean palette lookup.
//!
//! Encode: every dot is 8 samples of the colour's square wave (`palette::signal`), the colour
//! subcarrier advancing one of its 12 phases per sample. A scanline is 341 dots, so each line
//! starts 4 phases later than the one above, and a frame's start moves with the dot count since
//! power-on (`Nes::video_phase`; the short odd frames make the pattern crawl).
//!
//! Decode: luma is the mean over one subcarrier period (12 samples), I and Q the signal times
//! the subcarrier's cosine and sine averaged over two periods (chroma has the narrower band), then
//! the FCC YIQ matrix. On a flat field this is exactly `palette::color`, so colours match the
//! plain picture; at edges the colours bleed and fringe the way they did on a set. Every sum is a
//! difference of running totals, so a frame costs a few hundred thousand multiply-adds.

use crate::config::{SCREEN_H, SCREEN_W};
use nes_test::palette;

/// Output columns per line: 2 per dot (4 samples each).
pub const OUT_W: usize = SCREEN_W * 2;
const SAMPLES: usize = 8;
/// Padding samples on each side of a line (the edge dots continued), at least the widest window.
const PAD: usize = 24;
const LINE: usize = SCREEN_W * SAMPLES + 2 * PAD;
const Y_HALF: usize = 6;
const C_HALF: usize = 12;

pub struct Ntsc {
    /// Level of every game texel (index | emphasis << 6) at every phase.
    levels: Vec<[f32; 12]>,
    cos: [f32; 12],
    sin: [f32; 12],
    sy: Vec<f32>,
    si: Vec<f32>,
    sq: Vec<f32>,
    out: Vec<u32>,
}

impl Default for Ntsc {
    fn default() -> Self {
        Self::new()
    }
}

impl Ntsc {
    pub fn new() -> Self {
        let levels = (0..512u16).map(|t| std::array::from_fn(|p| palette::signal((t & 0x3F) as u8, (t >> 6) as u8, p as u32) as f32)).collect();
        Ntsc {
            levels,
            cos: std::array::from_fn(|p| palette::angle(p as u32).cos() as f32),
            sin: std::array::from_fn(|p| palette::angle(p as u32).sin() as f32),
            sy: vec![0.0; LINE + 1],
            si: vec![0.0; LINE + 1],
            sq: vec![0.0; LINE + 1],
            out: vec![0; OUT_W * SCREEN_H],
        }
    }

    /// Decode a finished frame (game texels only) whose subcarrier phase is `phase3`. Returns
    /// `OUT_W` x 240 0RGB pixels.
    pub fn render(&mut self, fb: &[u16], phase3: u8) -> &[u32] {
        for y in 0..SCREEN_H {
            let row = &fb[y * SCREEN_W..(y + 1) * SCREEN_W];
            // phase of sample 0 of dot 1 (the first visible one) on line y
            let base = (phase3 as usize * SAMPLES + (y * 341 + 1) * SAMPLES) % 12;
            let (mut ty, mut ti, mut tq) = (0.0f32, 0.0f32, 0.0f32);
            for s in 0..LINE {
                let dot = (s as isize - PAD as isize).div_euclid(SAMPLES as isize).clamp(0, SCREEN_W as isize - 1) as usize;
                let p = (base + 12 * PAD + s - PAD) % 12;
                let v = self.levels[(row[dot] & 0x1FF) as usize][p];
                ty += v;
                ti += v * self.cos[p];
                tq += v * self.sin[p];
                self.sy[s + 1] = ty;
                self.si[s + 1] = ti;
                self.sq[s + 1] = tq;
            }
            let out = &mut self.out[y * OUT_W..(y + 1) * OUT_W];
            for (ox, px) in out.iter_mut().enumerate() {
                let c = PAD + ox * (SAMPLES / 2) + SAMPLES / 4;
                let luma = (self.sy[c + Y_HALF] - self.sy[c - Y_HALF]) / (2 * Y_HALF) as f32;
                let i = (self.si[c + C_HALF] - self.si[c - C_HALF]) / (2 * C_HALF) as f32;
                let q = (self.sq[c + C_HALF] - self.sq[c - C_HALF]) / (2 * C_HALF) as f32;
                let [r, g, b] = palette::yiq_to_rgb(luma as f64, i as f64, q as f64).map(|x| (x * 255.0 + 0.5) as u32);
                *px = r << 16 | g << 8 | b;
            }
        }
        &self.out
    }
}

/// Whether every texel is a game colour (the overlay's dimmed and Pixel texels have no signal;
/// such frames take the plain path).
pub fn all_game(fb: &[u16]) -> bool {
    fb.iter().all(|&t| t & 0x7FFF < crate::pixels::GAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(texel: u16) -> Vec<u16> {
        vec![texel; SCREEN_W * SCREEN_H]
    }

    #[test]
    fn a_flat_field_decodes_to_the_palette_colour() {
        let mut n = Ntsc::new();
        for texel in [0x0F, 0x30, 0x16, 0x2A, 0x12, 0x21 | 1 << 6, 0x38 | 5 << 6, 0x00, 0x3D] {
            let want = palette::color((texel & 0x3F) as u8, (texel >> 6) as u8);
            for phase in 0..3 {
                let out = n.render(&flat(texel), phase);
                for &px in [out[0], out[OUT_W * 100 + 255], out[OUT_W * 239 + OUT_W - 1]].iter() {
                    let got = [(px >> 16) as u8, (px >> 8) as u8, px as u8];
                    for ch in 0..3 {
                        assert!((got[ch] as i32 - want[ch] as i32).abs() <= 1, "{texel:#x} phase {phase}: {got:?} vs {want:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn greys_carry_no_chroma_and_edges_fringe() {
        let mut n = Ntsc::new();
        // columns $x0 and $xD are flat levels: away from an edge a grey bar stays grey (a sharp
        // luma edge itself does put out chroma, the cross-colour of a real set)
        let mut fb = flat(0x0F);
        for y in 0..SCREEN_H {
            for x in 0..SCREEN_W {
                fb[y * SCREEN_W + x] = [0x0F, 0x30, 0x2D, 0x10][x / 32 % 4];
            }
        }
        let out = n.render(&fb, 1).to_vec();
        for y in [0, 120, 239] {
            for x in 0..OUT_W {
                if (x % 64) < 8 || (x % 64) >= 56 {
                    continue;
                }
                let px = out[y * OUT_W + x];
                let (r, g, b) = ((px >> 16) & 0xFF, (px >> 8) & 0xFF, px & 0xFF);
                assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "grey stays grey at {x}: {px:06X}");
            }
        }
        // a red bar on blue bleeds: the columns next to the edge are neither colour
        let mut fb = flat(0x12);
        for y in 0..SCREEN_H {
            for x in 128..SCREEN_W {
                fb[y * SCREEN_W + x] = 0x16;
            }
        }
        let out = n.render(&fb, 0).to_vec();
        let (blue, red, edge) = (out[120 * OUT_W + 100], out[120 * OUT_W + 400], out[120 * OUT_W + 256]);
        assert!(edge != blue && edge != red, "the edge mixes: {blue:06X} {edge:06X} {red:06X}");
    }

    #[test]
    fn the_pattern_moves_with_the_frame_phase() {
        let mut n = Ntsc::new();
        let mut fb = flat(0x0F);
        for (i, t) in fb.iter_mut().enumerate() {
            *t = if (i / 2) % 2 == 0 { 0x30 } else { 0x0F };
        }
        let a = n.render(&fb, 0).to_vec();
        let b = n.render(&fb, 1).to_vec();
        assert_ne!(a, b, "dot crawl: another phase, another artifact pattern");
    }
}
