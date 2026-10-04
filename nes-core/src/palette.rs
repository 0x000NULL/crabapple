//! A generated 2C02 palette: 64 colours x 8 emphasis combinations, computed from the composite
//! signal levels documented on the nesdev wiki ("NTSC video"), not from a captured .pal file.
//!
//! Each colour is a square wave over 12 subcarrier phases between a low and a high level; hue 0
//! is a flat high level, hue $D a flat low level, $E/$F black. Emphasis attenuates the phases
//! belonging to its colour. The 12 samples are demodulated to YIQ and converted to sRGB.
//!
//! Pure computation with no dependencies, so the harness, the frontend and nes-ffi share it.

const LOW: [f64; 4] = [0.228, 0.312, 0.552, 0.880];
const HIGH: [f64; 4] = [0.616, 0.840, 1.100, 1.100];
const BLACK: f64 = 0.312;
const WHITE: f64 = 1.100;
const ATTENUATION: f64 = 0.746;
/// Hue rotation (in subcarrier phases) aligning colour $x8 with the expected yellow-orange.
const HUE_SHIFT: f64 = 4.0;

fn in_phase(color: u32, phase: u32) -> bool {
    (color + phase) % 12 < 6
}

/// The composite level (0 = black, 1 = white) of palette index `idx` with emphasis `emph` at
/// subcarrier phase `p` (0..12). An NTSC filter strings these together, 8 phases per dot.
pub fn signal(idx: u8, emph: u8, p: u32) -> f64 {
    let hue = (idx & 0x0F) as u32;
    let luma = ((idx >> 4) & 3) as usize;
    let (lo, hi) = if hue >= 0x0E { (LOW[1], LOW[1]) } else { (LOW[luma], HIGH[luma]) };
    let mut s = match hue {
        0x00 => hi,
        0x0D..=0x0F => lo,
        _ => {
            if in_phase(hue, p) {
                hi
            } else {
                lo
            }
        }
    };
    let attenuate = hue < 0x0E
        && ((emph & 1 != 0 && in_phase(0x0, p)) || (emph & 2 != 0 && in_phase(0x4, p)) || (emph & 4 != 0 && in_phase(0x8, p)));
    if attenuate {
        s *= ATTENUATION;
    }
    (s - BLACK) / (WHITE - BLACK)
}

/// The demodulation angle of subcarrier phase `p`: I is the signal times its cosine, Q times
/// its sine.
pub fn angle(p: u32) -> f64 {
    std::f64::consts::PI * (p as f64 + HUE_SHIFT) / 6.0
}

/// YIQ -> RGB (FCC matrix), each channel clamped to 0..1.
pub fn yiq_to_rgb(y: f64, i: f64, q: f64) -> [f64; 3] {
    let r = y + 0.946_882 * i + 0.623_557 * q;
    let g = y - 0.274_788 * i - 0.635_691 * q;
    let b = y - 1.108_545 * i + 1.709_007 * q;
    [r, g, b].map(|x| x.clamp(0.0, 1.0))
}

/// RGB for palette index `idx` (0..64) with emphasis bits `emph` (PPUMASK bits 5-7 as 0..8).
pub fn color(idx: u8, emph: u8) -> [u8; 3] {
    let (mut y, mut i, mut q) = (0.0f64, 0.0f64, 0.0f64);
    for p in 0..12u32 {
        let v = signal(idx, emph, p);
        let a = angle(p);
        y += v;
        i += v * a.cos();
        q += v * a.sin();
    }
    y /= 12.0;
    i /= 12.0;
    q /= 12.0;
    yiq_to_rgb(y, i, q).map(|x| (x * 255.0 + 0.5) as u8)
}

/// The full 512-entry table indexed by the core's pixel format (index | emphasis << 6), NTSC.
pub fn table() -> Vec<[u8; 3]> {
    (0..512u16).map(|p| color((p & 0x3F) as u8, (p >> 6) as u8)).collect()
}

/// The table for a region. The PAL and Dendy PPUs (2C07 and clones) swap the red and green
/// emphasis bits of PPUMASK.
pub fn table_for(region: crate::Region) -> Vec<[u8; 3]> {
    if region == crate::Region::Ntsc {
        return table();
    }
    (0..512u16)
        .map(|p| {
            let e = (p >> 6) as u8;
            let swapped = (e & 4) | (e & 1) << 1 | (e & 2) >> 1;
            color((p & 0x3F) as u8, swapped)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pal_swaps_red_green_emphasis() {
        let ntsc = table();
        let pal = table_for(crate::Region::Pal);
        assert_eq!(pal[0x20 | 1 << 6], ntsc[0x20 | 2 << 6]);
        assert_eq!(pal[0x20 | 4 << 6], ntsc[0x20 | 4 << 6]);
    }

    #[test]
    fn landmarks() {
        let [r, g, b] = color(0x16, 0);
        assert!(r > g && r > b, "$16 is red: {r},{g},{b}");
        let [r, g, b] = color(0x12, 0);
        assert!(b > r && b > g, "$12 is blue: {r},{g},{b}");
        let [r, g, b] = color(0x1A, 0);
        assert!(g > r && g > b, "$1A is green: {r},{g},{b}");
        assert_eq!(color(0x0F, 0), [0, 0, 0]);
        let [r, g, b] = color(0x30, 0);
        assert!(r > 240 && g > 240 && b > 240, "$30 is white");
        let [r, g, b] = color(0x20, 1); // red emphasis tints white red
        assert!(r > g && r > b, "red emphasis: {r},{g},{b}");
    }
}
