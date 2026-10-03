//! The NES picture format for the generic drawing code. A texel of the core's frame buffer is a
//! 6-bit palette index plus the three emphasis bits (bits 6-8): 512 colours, generated from the
//! composite signal levels by `nes_test::palette`. `Canvas::blit_indexed` and the window's fast
//! path look every texel up in one table, indexed by `texel & 0x7FFF`:
//!
//! | texels        | colours                                                              |
//! |---------------|----------------------------------------------------------------------|
//! | `0..512`      | the game palette (`palette::table_for(region)`, see `set_region`)    |
//! | `512..1024`   | the same, dimmed behind the pause menu (`I - I*EVY/16`, EVY 9)       |
//! | `1024..1536`  | the same in grey (a save state that cannot be loaded)                |
//! | `1536..1542`  | the Pixel palette of the in-game overlay: cream, shade, ink, red, dim, empty |
//!
//! Bit 15 is never a colour bit: the blits treat it as "transparent". The overlay draws into a
//! copy of the frame with these texels, so it never needs RGB.

use crate::ui::mark::{Px, Sprite, SPRITE};
use crate::ui::tokens::pixel as tok;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// Number of game colours (index | emphasis << 6).
pub const GAME: u16 = 512;
pub const DIM_BASE: u16 = 512;
pub const GREY_BASE: u16 = 1024;
pub const PIXEL_BASE: u16 = 1536;

pub const CREAM: u16 = PIXEL_BASE;
pub const SHADE: u16 = PIXEL_BASE + 1;
pub const INK: u16 = PIXEL_BASE + 2;
pub const RED: u16 = PIXEL_BASE + 3;
pub const DIM: u16 = PIXEL_BASE + 4;
pub const EMPTY: u16 = PIXEL_BASE + 5;

const LUT_LEN: usize = PIXEL_BASE as usize + 6;

fn pack(c: [u8; 3]) -> u32 {
    (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

/// `I - I*EVY/16` on each 8-bit channel (the GBA's BLDY maths, which the overlay keeps).
pub fn dim_rgb(c: [u8; 3], evy: u32) -> [u8; 3] {
    c.map(|v| (v as u32 - v as u32 * evy / 16) as u8)
}

/// Rec. 601 luma as grey.
pub fn grey_rgb(c: [u8; 3]) -> [u8; 3] {
    let y = ((c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114 + 500) / 1000) as u8;
    [y, y, y]
}

/// The region whose colours `lut()` returns. The PAL and Dendy PPUs swap the red and green
/// emphasis bits, so their table differs from NTSC's in the emphasised entries only.
static PAL_COLOURS: AtomicBool = AtomicBool::new(false);

/// Selects the colour table for the loaded game's region (called when a session starts).
pub fn set_region(region: nes_core::Region) {
    PAL_COLOURS.store(region != nes_core::Region::Ntsc, Ordering::Relaxed);
}

fn build(pal: Vec<[u8; 3]>) -> Vec<u32> {
    assert_eq!(pal.len(), GAME as usize, "512 game colours");
    let mut v = Vec::with_capacity(LUT_LEN);
    v.extend(pal.iter().map(|c| pack(*c)));
    v.extend(pal.iter().map(|c| pack(dim_rgb(*c, tok::DIM_EVY as u32))));
    v.extend(pal.iter().map(|c| pack(grey_rgb(*c))));
    v.extend([tok::CREAM, tok::SHADE, tok::INK, tok::RED, tok::DIM, tok::EMPTY].map(pack));
    v
}

/// Texel -> 0RGB8888 for a region (see the module table).
pub fn lut_for(region: nes_core::Region) -> &'static [u32] {
    static NTSC: OnceLock<Vec<u32>> = OnceLock::new();
    static PAL: OnceLock<Vec<u32>> = OnceLock::new();
    if region == nes_core::Region::Ntsc {
        NTSC.get_or_init(|| build(nes_test::palette::table()))
    } else {
        PAL.get_or_init(|| build(nes_test::palette::table_for(nes_core::Region::Pal)))
    }
}

/// Texel -> 0RGB8888 for the current region (`set_region`; NTSC until a PAL game loads).
pub fn lut() -> &'static [u32] {
    lut_for(if PAL_COLOURS.load(Ordering::Relaxed) { nes_core::Region::Pal } else { nes_core::Region::Ntsc })
}

/// RGB of a texel.
pub fn rgb(texel: u16) -> [u8; 3] {
    let c = lut()[(texel & 0x7FFF) as usize];
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// The dimmed texel of a game texel (overlay texels stay as they are).
pub fn dim(texel: u16) -> u16 {
    if texel & 0x7FFF < GAME {
        DIM_BASE + (texel & 0x1FF)
    } else {
        texel
    }
}

/// The grey texel of a game texel.
pub fn grey(texel: u16) -> u16 {
    if texel & 0x7FFF < GAME {
        GREY_BASE + (texel & 0x1FF)
    } else {
        texel
    }
}

/// A 256x240 frame as packed RGB8 (library art, PNG files).
pub fn frame_rgb(fb: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(fb.len() * 3);
    for &p in fb {
        out.extend_from_slice(&rgb(p));
    }
    out
}

/// The mark on paper: all four Pixel colours, the rest transparent.
pub fn mark_paper(s: &Sprite) -> [u16; SPRITE * SPRITE] {
    s.bgr555(|p| match p {
        Px::Ink => Some(INK),
        Px::Cream => Some(CREAM),
        Px::Red => Some(RED),
        Px::Shade => Some(SHADE),
        Px::None => None,
    })
}

/// The mark on an ink screen: outline in cream, seeds in red, body transparent.
pub fn mark_night(s: &Sprite) -> [u16; SPRITE * SPRITE] {
    s.bgr555(|p| match p {
        Px::Ink => Some(CREAM),
        Px::Red => Some(RED),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_sections() {
        let l = lut();
        assert_eq!(l.len(), LUT_LEN);
        let pal = nes_test::palette::table();
        assert_eq!(rgb(0x30), pal[0x30], "game colour");
        assert_eq!(rgb(0x30 | 1 << 6), pal[0x70], "emphasis bits index the table");
        assert_eq!(rgb(dim(0x30)), dim_rgb(pal[0x30], 9));
        assert_eq!(rgb(grey(0x16)), grey_rgb(pal[0x16]));
        assert_eq!(rgb(CREAM), tok::CREAM);
        assert_eq!(rgb(SHADE), tok::SHADE);
        assert_eq!(rgb(INK), tok::INK);
        assert_eq!(rgb(RED), tok::RED);
        assert_eq!(rgb(DIM), tok::DIM);
        assert_eq!(rgb(EMPTY), tok::EMPTY);
        assert_eq!(dim(RED), RED, "overlay colours are not dimmed");
        assert_eq!(dim_rgb([255, 16, 0], 9), [112, 7, 0]);
    }

    #[test]
    fn pal_table_swaps_red_and_green_emphasis() {
        use nes_core::Region;
        let (n, p) = (lut_for(Region::Ntsc), lut_for(Region::Pal));
        for c in 0..64usize {
            assert_eq!(n[c], p[c], "no emphasis: same colour");
            assert_eq!(n[c | 1 << 6], p[c | 2 << 6], "NTSC red emphasis = PAL green bit");
            assert_eq!(n[c | 2 << 6], p[c | 1 << 6]);
            assert_eq!(n[c | 4 << 6], p[c | 4 << 6], "blue is not swapped");
        }
        assert_eq!(&n[GAME as usize * 3..], &p[GAME as usize * 3..], "overlay colours");
    }
}
