//! minifb window: resizable, presents either a window-resolution canvas (menus) or the game
//! frame on a letterbox (fast path: texels -> 0RGB through `pixels::lut`, integer upscale), and
//! gathers the per-frame input snapshot.
//!
//! The picture is 256x240, or 256x224 with the overscan cropped (8 lines off the top and the
//! bottom). With the 8:7 pixel aspect on, each line is stretched to 8/7 of its width by
//! repeating whole columns (nearest neighbour, never smoothed); rows stay whole-number scaled.

use crate::config::{OVERSCAN, SCREEN_H, SCREEN_W};
use crate::ui::input::{actions, KeyMap, PadRepeat, UiInput};
use crate::ui::{Canvas, Rgb};
use anyhow::{anyhow, Result};
use basket_app::pads::PadPoll;
use minifb::{InputCallback, Key, KeyRepeat, MouseButton, MouseMode, Scale, ScaleMode, Window, WindowOptions};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// How the game picture is shaped on the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Shape {
    /// Hide 8 lines at the top and the bottom (what a TV hides).
    pub crop: bool,
    /// Stretch lines to the NTSC 8:7 pixel aspect.
    pub aspect_8_7: bool,
}

impl Shape {
    /// Lines of the frame that are shown.
    pub fn rows(self) -> std::ops::Range<usize> {
        if self.crop {
            OVERSCAN..SCREEN_H - OVERSCAN
        } else {
            0..SCREEN_H
        }
    }

    /// Width of the picture at `scale`.
    pub fn width_at(aspect: bool, scale: u32) -> u32 {
        let w = SCREEN_W as u32 * scale;
        if aspect {
            (w * 8 + 3) / 7
        } else {
            w
        }
    }

    /// Size of the picture at `scale`.
    pub fn size_at(self, scale: u32) -> (u32, u32) {
        (Self::width_at(self.aspect_8_7, scale), self.rows().len() as u32 * scale)
    }

    /// Largest whole-number scale at which the picture fits `w` x `h` (at least 1).
    pub fn fit_scale(self, w: u32, h: u32) -> u32 {
        let mut s = (h / self.rows().len() as u32).max(1);
        while s > 1 && Self::width_at(self.aspect_8_7, s) > w {
            s -= 1;
        }
        s
    }
}

/// The primary display's size in pixels.
#[cfg(windows)]
pub fn display_size() -> Option<(usize, usize)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: GetSystemMetrics takes an index and has no other preconditions.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (w > 0 && h > 0).then_some((w as usize, h as usize))
}

/// The primary display's size: not available through minifb off Windows, so `--fullscreen`
/// falls back to a borderless window of the remembered size there.
#[cfg(not(windows))]
pub fn display_size() -> Option<(usize, usize)> {
    None
}

/// The frame pixel under window point `m`, for a picture of `size` at `scale` whose top-left
/// is `origin` (the inverse of `Video::present_game`'s letterbox); `None` off the picture.
pub fn window_to_nes(m: (f32, f32), origin: (i32, i32), size: (u32, u32), scale: u32, shape: Shape) -> Option<(i32, i32)> {
    let (mx, my) = (m.0.floor() as i32 - origin.0, m.1.floor() as i32 - origin.1);
    if mx < 0 || my < 0 || mx >= size.0 as i32 || my >= size.1 as i32 {
        return None;
    }
    let x = mx * SCREEN_W as i32 / size.0 as i32;
    let y = my / scale.max(1) as i32 + shape.rows().start as i32;
    Some((x, y))
}

/// Upscale of an RGB picture `src_w` wide and 240 high (the NTSC filter's output) onto the same
/// rectangle `scale_into_at` fills: lines repeat `scale` times, columns are resampled nearest to
/// the picture's width.
pub fn scale_rgb_into_at(src: &[u32], src_w: usize, scale: usize, shape: Shape, out: &mut [u32], out_w: usize, x: i32, y: i32) {
    let pw = Shape::width_at(shape.aspect_8_7, scale as u32) as usize;
    let out_h = out.len() / out_w.max(1);
    let cols: Vec<(usize, usize)> = (0..pw)
        .filter_map(|dx| {
            let ox = x + dx as i32;
            (ox >= 0 && (ox as usize) < out_w).then(|| (ox as usize, dx * src_w / pw))
        })
        .collect();
    for (ry, line) in shape.rows().enumerate() {
        let srow = &src[line * src_w..(line + 1) * src_w];
        for dy in 0..scale {
            let oy = y + (ry * scale + dy) as i32;
            if oy < 0 || oy as usize >= out_h {
                continue;
            }
            let row0 = oy as usize * out_w;
            for &(ox, sx) in &cols {
                out[row0 + ox] = srow[sx];
            }
        }
    }
}

/// Nearest-neighbour upscale of a 256x240 frame into `out` (`out_w` wide), with the picture's
/// top-left at (x, y): rows `shape.rows()` at `scale`, columns at `scale` (or stretched to 8:7).
/// Rows and columns that fall outside `out` are skipped.
#[allow(clippy::too_many_arguments)]
pub fn scale_into_at(fb: &[u16], lut: &[u32], scale: usize, shape: Shape, out: &mut [u32], out_w: usize, x: i32, y: i32) {
    debug_assert_eq!(fb.len(), SCREEN_W * SCREEN_H);
    let out_h = out.len() / out_w.max(1);
    let dst_w = Shape::width_at(shape.aspect_8_7, scale as u32) as usize;
    // source column of every destination column
    let cols: Vec<usize> = (0..dst_w).map(|dx| dx * SCREEN_W / dst_w).collect();
    for (row, sy) in shape.rows().enumerate() {
        let src = &fb[sy * SCREEN_W..(sy + 1) * SCREEN_W];
        let dy0 = y + (row * scale) as i32;
        // the first scaled row is filled from the LUT, the rest are copies of it
        let mut first: Option<usize> = None;
        for r in 0..scale {
            let dy = dy0 + r as i32;
            if dy < 0 || dy >= out_h as i32 {
                continue;
            }
            let row0 = dy as usize * out_w;
            let x0 = x.max(0) as usize;
            let x1 = ((x + dst_w as i32).min(out_w as i32)).max(0) as usize;
            match first {
                Some(src_row) => {
                    if x1 > x0 {
                        out.copy_within(src_row + x0..src_row + x1, row0 + x0);
                    }
                }
                None => {
                    for dx in x0..x1 {
                        let p = src[cols[(dx as i32 - x) as usize]];
                        out[row0 + dx] = lut[(p & 0x7FFF) as usize];
                    }
                    first = Some(row0);
                }
            }
        }
    }
}

/// Post-processing on the upscaled picture (never in the core).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    None,
    /// Darkens the last row of every scaled line: the gaps between a CRT's scanlines.
    Scanlines,
    /// Averages with the previous presented picture: softens the 30 Hz flicker of sprites.
    FrameBlend,
    /// Decodes a simulated composite signal (`ntsc`): colour bleed, fringes, dot crawl.
    Ntsc,
}

/// Scanlines: darken every `scale`-th row of the `fw` x `fh` picture at (x, y).
pub fn scanlines(out: &mut [u32], out_w: usize, x: i32, y: i32, scale: usize, fw: usize, fh: usize) {
    if scale < 2 {
        return;
    }
    let out_h = out.len() / out_w.max(1);
    let darken = |p: u32| -> u32 {
        let r = ((p >> 16) & 0xFF) * 3 / 5;
        let g = ((p >> 8) & 0xFF) * 3 / 5;
        let b = (p & 0xFF) * 3 / 5;
        r << 16 | g << 8 | b
    };
    for row in (scale - 1..fh).step_by(scale) {
        let dy = y + row as i32;
        if dy < 0 || dy >= out_h as i32 {
            continue;
        }
        let base = dy as usize * out_w;
        for col in 0..fw {
            let dx = x + col as i32;
            if dx >= 0 && dx < out_w as i32 {
                out[base + dx as usize] = darken(out[base + dx as usize]);
            }
        }
    }
}

/// Frame blend: `out = (out + prev) / 2` per channel, then `prev = out`.
pub fn frame_blend(out: &mut [u32], prev: &mut Vec<u32>) {
    if prev.len() != out.len() {
        prev.clear();
        prev.extend_from_slice(out);
        return;
    }
    for (o, p) in out.iter_mut().zip(prev.iter_mut()) {
        let cur = *o;
        let a = ((cur ^ *p) & 0x00FE_FEFE) >> 1;
        let b = cur & *p;
        *o = a.wrapping_add(b);
        *p = cur;
    }
}

fn pack(c: Rgb) -> u32 {
    (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

struct CharSink(Arc<Mutex<Vec<char>>>);

impl InputCallback for CharSink {
    fn add_char(&mut self, uni_char: u32) {
        if let Some(c) = char::from_u32(uni_char) {
            if !c.is_control() {
                self.0.lock().unwrap().push(c);
            }
        }
    }
}

pub struct Video {
    window: Window,
    buf: Vec<u32>,
    chars: Arc<Mutex<Vec<char>>>,
    pad_repeat: PadRepeat,
    mouse_was_down: bool,
    pub filter: Filter,
    pub shape: Shape,
    prev: Vec<u32>,
    /// Where the last game frame went: top-left, size and scale (for the Zapper).
    picture: Option<((i32, i32), (u32, u32), u32)>,
    /// Players 3 and 4 (third and fourth gamepads, for a Four Score): low and high byte.
    pub extra_mask: u16,
    crosshair: bool,
    ntsc: crate::ntsc::Ntsc,
    /// Subcarrier phase of the frame about to be presented (`Nes::video_phase`).
    pub video_phase: u8,
}

impl Video {
    /// Open a resizable window of `w` x `h` client pixels.
    pub fn new(title: &str, w: usize, h: usize) -> Result<Self> {
        Self::open(title, w, h, false)
    }

    /// `--fullscreen`: a borderless window covering the display at its top-left corner (the
    /// display size where the platform reports it, else `w` x `h`).
    pub fn new_fullscreen(title: &str, w: usize, h: usize) -> Result<Self> {
        let (dw, dh) = display_size().unwrap_or((w, h));
        let mut v = Self::open(title, dw, dh, true)?;
        v.window.set_position(0, 0);
        Ok(v)
    }

    fn open(title: &str, w: usize, h: usize, borderless: bool) -> Result<Self> {
        let opts = WindowOptions { resize: !borderless, borderless, title: !borderless, scale: Scale::X1, scale_mode: ScaleMode::Stretch, ..WindowOptions::default() };
        let mut window = Window::new(title, w, h, opts).map_err(|e| anyhow!("creating window: {e}"))?;
        // minifb rate-limits update() to 250 fps by default; pacing is ours.
        window.set_target_fps(0);
        let chars = Arc::new(Mutex::new(Vec::new()));
        window.set_input_callback(Box::new(CharSink(chars.clone())));
        Ok(Video {
            window,
            buf: vec![0; w * h],
            chars,
            pad_repeat: PadRepeat::new(&crate::input::NES_BUTTONS),
            mouse_was_down: false,
            filter: Filter::None,
            shape: Shape::default(),
            prev: Vec::new(),
            picture: None,
            extra_mask: 0,
            crosshair: false,
            ntsc: crate::ntsc::Ntsc::new(),
            video_phase: 0,
        })
    }

    /// The Crabapple icon where the platform allows it (`basket_app::icon`); `cache_dir` holds
    /// the `.ico` Windows loads from disk.
    pub fn set_brand_icon(&mut self, cache_dir: Option<&std::path::Path>) {
        crate::icon::install(&mut self.window, cache_dir, &crate::brand::ICON);
    }

    /// Current client size.
    pub fn size(&self) -> (usize, usize) {
        let (w, h) = self.window.get_size();
        (w.max(1), h.max(1))
    }

    fn ensure_buf(&mut self) -> (usize, usize) {
        let (w, h) = self.size();
        if self.buf.len() != w * h {
            self.buf = vec![0; w * h];
        }
        (w, h)
    }

    /// Present the game frame at `scale` on a letterbox of colour `bg`; the picture is centred.
    pub fn present_game(&mut self, fb: &[u16], scale: u32, bg: Rgb) -> Result<()> {
        let (w, h) = self.ensure_buf();
        let scale = scale.max(1);
        let (pw, ph) = self.shape.size_at(scale);
        let (x, y) = ((w as i32 - pw as i32) / 2, (h as i32 - ph as i32) / 2);
        self.buf.fill(pack(bg));
        self.picture = Some(((x, y), (pw, ph), scale));
        if self.filter == Filter::Ntsc && crate::ntsc::all_game(fb) {
            let src = self.ntsc.render(fb, self.video_phase);
            scale_rgb_into_at(src, crate::ntsc::OUT_W, scale as usize, self.shape, &mut self.buf, w, x, y);
        } else {
            scale_into_at(fb, crate::pixels::lut(), scale as usize, self.shape, &mut self.buf, w, x, y);
        }
        match self.filter {
            Filter::None | Filter::Ntsc => {}
            Filter::Scanlines => scanlines(&mut self.buf, w, x, y, scale as usize, pw as usize, ph as usize),
            Filter::FrameBlend => frame_blend(&mut self.buf, &mut self.prev),
        }
        self.window.update_with_buffer(&self.buf, w, h).map_err(|e| anyhow!("presenting frame: {e}"))
    }

    /// Present a window-resolution canvas (it is resized to the window first by the caller).
    pub fn present_canvas(&mut self, canvas: &Canvas) -> Result<()> {
        self.picture = None;
        let (w, h) = self.ensure_buf();
        canvas.to_0rgb(&mut self.buf);
        if self.buf.len() != w * h {
            // the window changed size between layout and present; draw next frame instead
            self.window.update();
            return Ok(());
        }
        self.window.update_with_buffer(&self.buf, w, h).map_err(|e| anyhow!("presenting canvas: {e}"))
    }

    /// Pump window events without redrawing.
    pub fn poll(&mut self) {
        self.window.update();
    }

    pub fn is_open(&self) -> bool {
        self.window.is_open()
    }

    pub fn set_title(&mut self, title: &str) {
        self.window.set_title(title);
    }

    /// Everything that happened since the last update, as the screens want it. `maps` are the
    /// two players' keyboard layouts and `pads` their gamepads; the menus follow player 1.
    pub fn gather_input(&mut self, maps: [&KeyMap; 2], pads: &[PadPoll], now: Instant) -> UiInput {
        let pressed = self.window.get_keys_pressed(KeyRepeat::No);
        let repeated = self.window.get_keys_pressed(KeyRepeat::Yes);
        let down = self.window.get_keys();
        let chars: Vec<char> = std::mem::take(&mut *self.chars.lock().unwrap());
        let mouse = self.window.get_mouse_pos(MouseMode::Pass).unwrap_or((-1.0, -1.0));
        let mouse_down = self.window.get_mouse_down(MouseButton::Left);
        let clicked = mouse_down && !self.mouse_was_down;
        self.mouse_was_down = mouse_down;
        let wheel = self.window.get_scroll_wheel().map(|(_, y)| y).unwrap_or(0.0);
        let pad = |p: usize| pads.get(p).cloned().unwrap_or_default();
        let (p1, p2) = (pad(0), pad(1));
        let (pad_pressed, pad_repeated) = self.pad_repeat.update(p1.mask, now);
        let acts = actions(maps[0], &pressed, &repeated, pad_pressed, pad_repeated);
        let game_mask = crate::input::sanitize(maps[0].mask(|k| down.contains(&k)) | p1.mask);
        let game_mask_p2 = crate::input::sanitize(maps[1].mask(|k| down.contains(&k)) | p2.mask);
        // rebinding in Settings takes a button from any pad
        let mut pad_buttons = p1.pressed;
        for b in p2.pressed {
            if !pad_buttons.contains(&b) {
                pad_buttons.push(b);
            }
        }
        // An NES mask is one byte, so port 2 rides in the high byte of `game_mask` (UiInput is
        // the shared snapshot); `App` hands the two bytes to the two ports.
        let game_mask = game_mask | game_mask_p2 << 8;
        self.extra_mask = crate::input::sanitize(pad(2).mask) | crate::input::sanitize(pad(3).mask) << 8;
        UiInput { pressed, repeated, down, chars, mouse, mouse_down, clicked, wheel, actions: acts, pad_buttons, game_mask }
    }

    /// The Zapper as the mouse holds it: aimed at the picture point under the cursor (off the
    /// picture = at no light), the left button pulls the trigger, the right one fires away
    /// from the screen. `None` while no game frame is shown.
    pub fn zapper(&self) -> Option<nes_core::Zapper> {
        let (origin, size, scale) = self.picture?;
        let m = self.window.get_mouse_pos(MouseMode::Pass).unwrap_or((-1.0, -1.0));
        let right = self.window.get_mouse_down(MouseButton::Right);
        let aim = if right { None } else { window_to_nes(m, origin, size, scale, self.shape) };
        let (x, y) = aim.unwrap_or((-1, -1));
        Some(nes_core::Zapper { x, y, trigger: right || self.window.get_mouse_down(MouseButton::Left) })
    }

    /// A crosshair over the game while the Zapper is plugged in, the arrow otherwise.
    pub fn set_crosshair(&mut self, on: bool) {
        if on == self.crosshair {
            return;
        }
        self.crosshair = on;
        self.window.set_cursor_style(if on { minifb::CursorStyle::Crosshair } else { minifb::CursorStyle::Arrow });
    }

    pub fn is_key_down(&self, k: Key) -> bool {
        self.window.is_key_down(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(c: u16) -> Vec<u16> {
        vec![c; SCREEN_W * SCREEN_H]
    }

    #[test]
    fn scale_replicates_pixels() {
        let lut = crate::pixels::lut();
        let mut fb = frame(0x0F);
        fb[0] = 0x16; // (0,0)
        fb[SCREEN_W + 1] = 0x12; // (1,1)
        let scale = 3;
        let w = SCREEN_W * scale;
        let mut out = vec![0u32; w * SCREEN_H * scale];
        scale_into_at(&fb, lut, scale, Shape::default(), &mut out, w, 0, 0);
        for y in 0..3 {
            for x in 0..3 {
                assert_eq!(out[y * w + x], lut[0x16]);
                assert_eq!(out[(y + 3) * w + x + 3], lut[0x12]);
            }
        }
        assert_eq!(out[3], lut[0x0F]);
    }

    #[test]
    fn crop_and_aspect_shape_the_picture() {
        let s = Shape { crop: true, aspect_8_7: false };
        assert_eq!(s.size_at(1), (256, 224));
        assert_eq!(Shape { crop: false, aspect_8_7: true }.size_at(1), (293, 240));
        assert_eq!(Shape { crop: false, aspect_8_7: true }.size_at(3), (878, 720));
        assert_eq!(Shape::default().fit_scale(1280, 800), 3);
        assert_eq!(Shape { crop: true, aspect_8_7: false }.fit_scale(1280, 800), 3);
        assert_eq!(Shape { crop: true, aspect_8_7: true }.fit_scale(1280, 1000), 4, "4x is 1170 wide");
        assert_eq!(Shape { crop: false, aspect_8_7: true }.fit_scale(1100, 1000), 3, "width limits");
        // cropping drops the first 8 lines
        let lut = crate::pixels::lut();
        let mut fb = frame(0x0F);
        for x in 0..SCREEN_W {
            fb[8 * SCREEN_W + x] = 0x16;
        }
        let mut out = vec![0u32; 256 * 224];
        scale_into_at(&fb, lut, 1, s, &mut out, 256, 0, 0);
        assert_eq!(out[0], lut[0x16], "line 8 is on top");
        assert_eq!(out[256], lut[0x0F]);
        // 8:7 at 1x: 293 columns, every 7th source column doubled
        let mut fb = frame(0x0F);
        for y in 0..SCREEN_H {
            fb[y * SCREEN_W] = 0x16;
        }
        let a = Shape { crop: false, aspect_8_7: true };
        let mut out = vec![0u32; 293 * 240];
        scale_into_at(&fb, lut, 1, a, &mut out, 293, 0, 0);
        assert_eq!((out[0], out[1], out[2]), (lut[0x16], lut[0x16], lut[0x0F]), "column 0 shows twice");
    }

    #[test]
    fn filters() {
        let w = 8;
        let mut out = vec![0xFFFFFFu32; w * 8];
        scanlines(&mut out, w, 0, 0, 2, 4, 4);
        assert_eq!(out[0], 0xFFFFFF, "line interior untouched");
        assert_eq!(out[w], 0x999999, "the second row of every line darkened");
        assert_eq!(out[w + 5], 0xFFFFFF, "outside the picture");
        let mut a = vec![0x000000u32, 0xFFFFFF];
        let mut prev = Vec::new();
        frame_blend(&mut a, &mut prev);
        assert_eq!(a, vec![0x000000, 0xFFFFFF], "first frame passes through");
        let mut b = vec![0xFFFFFFu32, 0xFFFFFF];
        frame_blend(&mut b, &mut prev);
        assert_eq!(b[0], 0x7F7F7F);
        assert_eq!(b[1], 0xFFFFFF);
    }

    #[test]
    fn scale_at_offset_into_a_letterbox() {
        let lut = crate::pixels::lut();
        let mut fb = frame(0x1A);
        fb[SCREEN_W * SCREEN_H - 1] = 0x16;
        let (w, h) = (1280usize, 800usize);
        let mut out = vec![0x141414u32; w * h];
        scale_into_at(&fb, lut, 3, Shape::default(), &mut out, w, 256, 40);
        assert_eq!(out[39 * w + 256], 0x141414, "letterbox above");
        assert_eq!(out[40 * w + 255], 0x141414, "letterbox left");
        assert_eq!(out[40 * w + 256], lut[0x1A]);
        assert_eq!(out[(40 + 720 - 1) * w + 256 + 768 - 1], lut[0x16]);
        assert_eq!(out[(40 + 720) * w + 256], 0x141414, "letterbox below");
        // partially off-screen placement does not panic
        let mut small = vec![0u32; 100 * 100];
        scale_into_at(&fb, lut, 2, Shape { crop: true, aspect_8_7: true }, &mut small, 100, -50, -30);
        assert_eq!(small[0], lut[0x1A]);
    }

    #[test]
    fn window_points_map_back_to_frame_pixels() {
        let plain = Shape::default();
        // 3x picture at (100, 20): 768x720
        let (o, size) = ((100, 20), plain.size_at(3));
        assert_eq!(window_to_nes((100.0, 20.0), o, size, 3, plain), Some((0, 0)));
        assert_eq!(window_to_nes((100.0 + 767.0, 20.0 + 719.0), o, size, 3, plain), Some((255, 239)));
        assert_eq!(window_to_nes((99.0, 30.0), o, size, 3, plain), None, "left of the picture");
        assert_eq!(window_to_nes((868.0, 30.0), o, size, 3, plain), None, "right of it");
        assert_eq!(window_to_nes((-1.0, -1.0), o, size, 3, plain), None, "no mouse");
        // cropped and 8:7 at 2x: rows start at line 8, columns are 8/7 wide
        let tv = Shape { crop: true, aspect_8_7: true };
        let size = tv.size_at(2);
        assert_eq!(size, (585, 448));
        assert_eq!(window_to_nes((0.0, 0.0), (0, 0), size, 2, tv), Some((0, 8)));
        assert_eq!(window_to_nes((584.0, 447.0), (0, 0), size, 2, tv), Some((255, 231)));
        assert_eq!(window_to_nes((293.0, 224.0), (0, 0), size, 2, tv), Some((128, 120)));
        assert_eq!(window_to_nes((585.0, 0.0), (0, 0), size, 2, tv), None);
    }
}