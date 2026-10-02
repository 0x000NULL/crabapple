//! D Bench: the developer view (Strawberry's `docs/gui/SCREENS.md`, laid out for the NES).
//! Night palette. The game at 2x with its timing and the 32 entries of palette RAM under it;
//! on the right the PPU registers, the five APU channels with level meters and on/off ticks
//! (`Apu::mute`, bit per channel: P1 P2 T N D), and the CPU (registers, P flags, the current
//! instruction in nestest.log form).
//!
//! Everything is read from the live machine with side-effect-free accessors; the core keeps no
//! capture for this screen.

use crate::config::{SCREEN_H, SCREEN_W};
use crate::ui::fmt::fmt_frames;
use crate::ui::input::{Action, UiInput};
use crate::ui::text::Style;
use crate::ui::tokens::{font as f, layout as l, Palette, NIGHT};
use crate::ui::{widgets, Canvas};
use nes_core::{cpu, Nes, Region};

pub const GAME_SCALE: u32 = 2;
pub const CHANNEL_NAMES: [&str; 5] = ["PULSE 1", "PULSE 2", "TRIANGLE", "NOISE", "DMC"];
const SEGMENTS: u32 = 32;
const SEG_HOT: u32 = 25;

/// Everything the screen reads that is not in the machine itself.
pub struct BenchCtx<'a> {
    pub nes: &'a Nes,
    pub code: &'a str,
    /// The library's save id (`battery` / `none`).
    pub save: &'a str,
    /// The region's frame rate.
    pub rate: f64,
    /// Host time spent emulating the last frame, and the wall time between the last two presents.
    pub host_ms: f64,
    pub paced_ms: f64,
    /// Device-side audio underruns (None without audio).
    pub audio_underruns: Option<u64>,
    /// The game is advancing (P) rather than halted on this screen.
    pub running: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchOutcome {
    None,
    /// A channel tick changed: the app applies `channel_mute` to `Apu::mute`.
    MutesChanged,
}

#[derive(Clone, Debug)]
pub struct BenchScreen {
    /// Focus over the five channel ticks.
    pub focus: usize,
    /// `Apu::mute` bits: P1 P2 T N D.
    pub channel_mute: u8,
    /// Hit boxes recorded by the last render, for mouse clicks: (x, y, w, h, tick index).
    hits: Vec<(f32, f32, f32, f32, usize)>,
}

impl Default for BenchScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl BenchScreen {
    pub fn new() -> Self {
        BenchScreen { focus: 0, channel_mute: 0, hits: Vec::new() }
    }

    fn toggle(&mut self, i: usize) {
        if i < CHANNEL_NAMES.len() {
            self.channel_mute ^= 1 << i;
        }
    }

    pub fn update(&mut self, input: &UiInput) -> BenchOutcome {
        let n = CHANNEL_NAMES.len();
        let mut changed = false;
        if input.action(Action::Up) {
            self.focus = (self.focus + n - 1) % n;
        }
        if input.action(Action::Down) {
            self.focus = (self.focus + 1) % n;
        }
        if input.action(Action::Confirm) {
            self.toggle(self.focus);
            changed = true;
        }
        if input.clicked {
            if let Some(&(_, _, _, _, i)) = self.hits.iter().find(|(x, y, w, h, _)| input.hover(*x, *y, *w, *h)) {
                self.focus = i;
                self.toggle(i);
                changed = true;
            }
        }
        if changed {
            BenchOutcome::MutesChanged
        } else {
            BenchOutcome::None
        }
    }

    pub fn render(&mut self, cv: &mut Canvas, ctx: &BenchCtx) {
        let pal = &NIGHT;
        self.hits.clear();
        let w = cv.width();
        cv.clear(pal.bg);
        let region = region_name(ctx.nes.region);
        let context = format!("Developer view · {} · {} · {region}", ctx.code, crate::glue::abbrev_save(ctx.save));
        widgets::head(cv, "D", "Bench", Some(&context), None, pal);
        self.head_status(cv, ctx, pal);
        widgets::foot(
            cv,
            &[(&["P"], if ctx.running { "Halt" } else { "Run" }), (&["N"], "Step frame"), (&["Tab"], "Fast-forward"), (&["F1", "F3"], "Save · load"), (&["F4"], "Reset"), (&["F10"], "Dump registers"), (&["↑", "↓", "Z"], "Toggle channel")],
            Some(("F12", "Close bench")),
            pal,
        );

        // --- the game at 2x --------------------------------------------------------------
        let gx = l::MARGIN as i32;
        let gy = (l::HEAD_H + 17.0) as i32;
        let gw = SCREEN_W as i32 * GAME_SCALE as i32;
        let gh = SCREEN_H as i32 * GAME_SCALE as i32;
        cv.blit_indexed(ctx.nes.framebuffer(), SCREEN_W, SCREEN_H, crate::pixels::lut(), gx, gy, GAME_SCALE as usize);
        let cap = Style::data(f::DATA_SMALL).color(pal.fg2);
        let cy = (gy + gh) as f32 + 8.0;
        cv.text(gx as f32, cy, &format!("{} × {} · {}× · nearest", SCREEN_W, SCREEN_H, GAME_SCALE), &cap);
        cv.text_right((gx + gw) as f32, cy, &format!("host {:.2} ms / frame · paced {:.2} ms", ctx.host_ms, ctx.paced_ms), &cap);

        // --- palette RAM under the picture --------------------------------------------
        self.palette(cv, ctx, gx as f32, cy + 24.0, gw as f32, pal);

        // --- right column ----------------------------------------------------------------
        let cx = (gx + gw) as f32 + 48.0;
        let cw = w - l::MARGIN - cx;
        let mut y = l::HEAD_H + 17.0;
        y = self.ppu(cv, ctx, cx, y, cw, pal);
        y = self.sound(cv, ctx, cx, y + l::SECTION_GAP, cw, pal);
        self.cpu(cv, ctx, cx, y + l::SECTION_GAP, cw, pal);
    }

    fn head_status(&self, cv: &mut Canvas, ctx: &BenchCtx, pal: &Palette) {
        let word = if !ctx.running {
            "HALTED"
        } else if ctx.nes.cpu.jammed {
            "JAMMED"
        } else {
            "RUNNING"
        };
        let (line, dot) = ctx.nes.bus.ppu_position();
        let text = format!("{word}  FR {}  LINE {line} DOT {dot}", fmt_frames(ctx.nes.bus.ppu.frame));
        let st = Style::data(f::DATA_SMALL + 0.5).color(pal.fg2);
        let tw = cv.measure(&text, &st);
        let x = cv.width() - l::MARGIN - tw;
        let y = (l::HEAD_H - l::HEAD_RULE - st.size * 1.2) / 2.0 + 1.0;
        cv.text(x, y, &text, &st);
        cv.fill_rect(x - 16.0, y + 3.0, 8.0, 8.0, pal.spot);
    }

    fn section(&self, cv: &mut Canvas, x: f32, y: f32, title: &str, context: &str, pal: &Palette) -> f32 {
        let ts = Style::display(18.0).color(pal.fg);
        let tw = cv.text(x, y, title, &ts);
        let cs = Style::label().color(pal.fg2);
        cv.text(x + tw + 10.0, y + 4.0, context, &cs);
        y + 26.0
    }

    /// The 32 bytes of palette RAM as swatches: background then sprite palettes.
    fn palette(&self, cv: &mut Canvas, ctx: &BenchCtx, x: f32, y: f32, w: f32, pal: &Palette) {
        let hz = ctx.nes.bus.timing.cpu_hz().round() as u64;
        let y = self.section(cv, x, y, "Palette", &format!("{} HZ CPU · {:.2} FPS · CYCLE {}", fmt_thousands(hz), ctx.rate, fmt_thousands(ctx.nes.bus.cycles)), pal);
        let sw = (w / 16.0).floor();
        let sh = 20.0;
        let ls = Style::data(f::DATA_SMALL - 1.0).color(pal.fg2);
        let ram = ctx.nes.bus.ppu.palette;
        for (i, &c) in ram.iter().enumerate() {
            let (col, row) = (i % 16, i / 16);
            let sx = x + col as f32 * sw;
            let sy = y + row as f32 * (sh + 16.0);
            let rgb = crate::pixels::rgb((c & 0x3F) as u16);
            cv.fill_rect(sx, sy, sw - 2.0, sh, rgb);
            cv.text(sx, sy + sh + 2.0, &format!("{:02X}", c & 0x3F), &ls);
        }
    }

    fn ppu(&mut self, cv: &mut Canvas, ctx: &BenchCtx, x: f32, y: f32, w: f32, pal: &Palette) -> f32 {
        let p = &ctx.nes.bus.ppu;
        let y = self.section(cv, x, y, "Picture", &format!("PPUCTRL {:02X} · PPUMASK {:02X}", p.ctrl, p.mask), pal);
        let ls = Style::data(f::DATA_SMALL).color(pal.fg2);
        let vs = Style::data(f::DATA_SMALL).color(pal.fg);
        // the two registers bit by bit, high bit first (nesdev names)
        let rows: [(&str, u8, [&str; 8]); 2] = [("CTRL", p.ctrl, ["V", "P", "H", "B", "S", "I", "N", "N"]), ("MASK", p.mask, ["B", "G", "R", "s", "b", "M", "m", "G"])];
        for (r, (name, v, bits)) in rows.iter().enumerate() {
            let ry = y + r as f32 * 22.0;
            cv.text(x, ry + 2.0, name, &ls);
            let mut fx = x + 46.0;
            for (i, b) in bits.iter().enumerate() {
                let on = v & (0x80 >> i) != 0;
                flag_box(cv, fx, ry, b, on, &vs, &ls, pal);
                fx += 20.0;
            }
        }
        let ry = y + 2.0 * 22.0 + 4.0;
        let mode = match (p.mask & 0x08 != 0, p.mask & 0x10 != 0) {
            (false, false) => "rendering off",
            (true, false) => "background only",
            (false, true) => "sprites only",
            (true, true) => "background + sprites",
        };
        cv.text(x, ry, &format!("v {:04X}  t {:04X}  fine x {}  w {}", p.v, p.t, p.fine_x, p.w as u8), &vs);
        cv.text_right(x + w, ry, mode, &ls);
        let sprites = if p.ctrl & 0x20 != 0 { "8×16" } else { "8×8" };
        cv.text(x, ry + 18.0, &format!("sprites {sprites} · OAMADDR {:02X} · NMI {}", p.oam_addr, if p.ctrl & 0x80 != 0 { "on" } else { "off" }), &ls);
        ry + 18.0 + 18.0
    }

    fn sound(&mut self, cv: &mut Canvas, ctx: &BenchCtx, x: f32, y: f32, w: f32, pal: &Palette) -> f32 {
        let apu = &ctx.nes.bus.apu;
        let mut ctxt = format!("{} HZ · STATUS {:02X}", fmt_thousands(apu.sample_rate() as u64), apu.peek_status());
        if let Some(u) = ctx.audio_underruns {
            ctxt.push_str(&format!(" · DEVICE UNDERRUNS {u}"));
        }
        let y = self.section(cv, x, y, "Sound", &ctxt, pal);
        let ls = Style::data(f::DATA_SMALL).color(pal.fg);
        let cs = Style::data(f::DATA_SMALL - 1.0).color(pal.fg2);
        let row_h = 22.0;
        let meter_x = x + 100.0;
        let cap_w = 100.0;
        let meter_w = w - 100.0 - cap_w - 8.0;
        let seg_w = (meter_w / SEGMENTS as f32).floor();
        let cpu_hz = ctx.nes.bus.timing.cpu_hz();
        let levels = [apu.pulse1.output(), apu.pulse2.output(), apu.triangle.output(), apu.noise.output(), apu.dmc.level];
        for ch in 0..CHANNEL_NAMES.len() {
            let ry = y + ch as f32 * row_h;
            let muted = self.channel_mute & (1 << ch) != 0;
            widgets::tick(cv, x, ry + 1.0, !muted, pal);
            self.hits.push((x, ry, 90.0, row_h, ch));
            let st = if ch == self.focus { ls.color(pal.spot) } else { ls };
            cv.text(x + 20.0, ry + 2.0, CHANNEL_NAMES[ch], &st);
            let level = meter_level(ch, levels[ch]);
            for s in 0..SEGMENTS {
                let sx = meter_x + s as f32 * seg_w;
                let on = s < level && !muted;
                let c = if !on {
                    pal.line
                } else if s >= SEG_HOT {
                    pal.spot
                } else {
                    pal.fg
                };
                cv.fill_rect(sx, ry + 3.0, seg_w - 2.0, 10.0, c);
            }
            let caption = match ch {
                0 => pulse_caption(apu.pulse1.period, apu.pulse1.len.counter, cpu_hz),
                1 => pulse_caption(apu.pulse2.period, apu.pulse2.len.counter, cpu_hz),
                2 => format!("length {}", apu.triangle.len.counter),
                3 => format!("length {}", apu.noise.len.counter),
                _ => format!("{} bytes left", apu.dmc.remaining),
            };
            cv.text_right(x + w, ry + 3.0, &caption, &cs);
        }
        y + CHANNEL_NAMES.len() as f32 * row_h
    }

    fn cpu(&self, cv: &mut Canvas, ctx: &BenchCtx, x: f32, y: f32, w: f32, pal: &Palette) {
        let c = &ctx.nes.cpu;
        let y = self.section(cv, x, y, "CPU", &format!("2A03 · {} INSTRUCTIONS", fmt_thousands(c.instr_count)), pal);
        let ls = Style::data(f::DATA_SMALL).color(pal.fg2);
        let vs = Style::data(f::DATA_SMALL).color(pal.fg);
        let col_w = w / 6.0;
        let regs: [(&str, String); 6] = [("A", format!("{:02X}", c.a)), ("X", format!("{:02X}", c.x)), ("Y", format!("{:02X}", c.y)), ("S", format!("{:02X}", c.s)), ("P", format!("{:02X}", c.p)), ("PC", format!("{:04X}", c.pc))];
        for (i, (name, v)) in regs.iter().enumerate() {
            let cx = x + i as f32 * col_w;
            cv.text(cx, y, name, &ls);
            let st = if *name == "PC" { vs.color(pal.spot) } else { vs };
            cv.text(cx + 24.0, y, v, &st);
        }
        // P flags
        let fy = y + 26.0;
        cv.text(x, fy + 2.0, "P", &ls);
        let flags = [("N", cpu::N), ("V", cpu::V), ("U", cpu::U), ("B", cpu::B), ("D", cpu::D), ("I", cpu::I), ("Z", cpu::Z), ("C", cpu::C)];
        let mut fx = x + 46.0;
        for (name, bit) in flags {
            flag_box(cv, fx, fy, name, c.p & bit != 0, &vs, &ls, pal);
            fx += 20.0;
        }
        // the current instruction, as nestest.log prints it
        let ly = fy + 30.0;
        cv.fill_rect(x - 8.0, ly - 1.0, 2.0, 16.0, pal.spot);
        let line = ctx.nes.trace_line();
        let (code, regs) = line.split_at(line.find("A:").unwrap_or(line.len()));
        let code = cv.fonts.ellipsize(&vs, code.trim_end(), w);
        cv.text(x, ly, &code, &vs.color(pal.spot));
        let regs = cv.fonts.ellipsize(&ls, regs.trim(), w);
        cv.text(x, ly + 18.0, &regs, &ls);
    }
}

/// A 16 px flag square: filled when set.
#[allow(clippy::too_many_arguments)]
fn flag_box(cv: &mut Canvas, x: f32, y: f32, name: &str, on: bool, on_st: &Style, off_st: &Style, pal: &Palette) {
    if on {
        cv.fill_rect(x, y, 16.0, 16.0, pal.fg);
        cv.text_center(x + 8.0, y + 2.0, name, &on_st.color(pal.bg));
    } else {
        cv.stroke_rect(x, y, 16.0, 16.0, 1.0, pal.line);
        cv.text_center(x + 8.0, y + 2.0, name, off_st);
    }
}

pub fn region_name(r: Region) -> &'static str {
    match r {
        Region::Ntsc => "NTSC",
        Region::Pal => "PAL",
        Region::Dendy => "DENDY",
    }
}

fn pulse_caption(period: u16, length: u8, cpu_hz: f64) -> String {
    if period < 8 || length == 0 {
        return "silent".to_string();
    }
    format!("{} Hz", fmt_thousands((cpu_hz / (16.0 * (period as f64 + 1.0))).round() as u64))
}

fn fmt_thousands(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Segments lit for a channel level: pulse, triangle and noise are 0..=15, the DMC 0..=127.
pub fn meter_level(ch: usize, level: u8) -> u32 {
    let (max, v) = if ch == 4 { (127.0, level.min(127) as f32) } else { (15.0, level.min(15) as f32) };
    (v / max * SEGMENTS as f32).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Fonts;

    fn machine() -> Nes {
        Nes::new(&crate::glue::tests::test_rom(false), nes_core::Options::default()).unwrap()
    }

    #[test]
    fn meter_scaling_and_captions() {
        assert_eq!(meter_level(0, 0), 0);
        assert_eq!(meter_level(2, 15), 32);
        assert_eq!(meter_level(4, 127), 32);
        assert_eq!(meter_level(4, 64), 16);
        assert_eq!(fmt_thousands(1_789_773), "1 789 773");
        assert_eq!(fmt_thousands(999), "999");
        assert_eq!(pulse_caption(253, 10, 1_789_773.0), "440 Hz");
        assert_eq!(pulse_caption(5, 10, 1_789_773.0), "silent");
        assert_eq!(region_name(Region::Pal), "PAL");
    }

    #[test]
    fn ticks_toggle_mutes_by_focus_and_click() {
        let mut b = BenchScreen::new();
        let up = UiInput { actions: vec![Action::Up], ..Default::default() };
        assert_eq!(b.update(&up), BenchOutcome::None);
        assert_eq!(b.focus, 4, "wraps to the DMC");
        let confirm = UiInput { actions: vec![Action::Confirm], ..Default::default() };
        assert_eq!(b.update(&confirm), BenchOutcome::MutesChanged);
        assert_eq!(b.channel_mute, 1 << 4);
        b.focus = 2;
        b.update(&confirm);
        assert_eq!(b.channel_mute, (1 << 4) | (1 << 2));
        b.hits.push((10.0, 10.0, 50.0, 10.0, 0));
        let click = UiInput { clicked: true, mouse: (20.0, 15.0), ..Default::default() };
        assert_eq!(b.update(&click), BenchOutcome::MutesChanged);
        assert_eq!(b.channel_mute, (1 << 4) | (1 << 2) | 1);
        assert_eq!(b.focus, 0);
    }

    fn ctx(nes: &Nes, running: bool) -> BenchCtx<'_> {
        BenchCtx { nes, code: "1A2B3C4D", save: "none", rate: 60.0988, host_ms: 0.5, paced_ms: 16.64, audio_underruns: running.then_some(0), running }
    }

    #[test]
    fn renders_the_machine() {
        let mut nes = machine();
        nes.run_frame();
        let mut cv = Canvas::new(1280, 800, Fonts::new());
        let mut b = BenchScreen::new();
        b.render(&mut cv, &ctx(&nes, false));
        assert_eq!(b.hits.len(), 5);
        assert_eq!(cv.pixel(640, 55), NIGHT.fg, "head rule");
        let spot = (0..1280u32).flat_map(|x| (0..800u32).map(move |y| (x, y))).filter(|&(x, y)| cv.pixel(x, y) == NIGHT.spot).count();
        assert!(spot > 10, "status square, PC, instruction: {spot}");
    }

    #[test]
    fn pinned_bench_renders() {
        let mut nes = machine();
        nes.run_frame();
        let mut cv = Canvas::new(1280, 800, Fonts::new());
        let mut b = BenchScreen::new();
        b.render(&mut cv, &ctx(&nes, false));
        crate::pinned::check_canvas("bench-idle", &cv);
        for _ in 0..3 {
            nes.run_frame();
        }
        b.channel_mute = 0b00110;
        b.focus = 1;
        // a picture to look at: the synthetic frame, and a palette in palette RAM
        nes.bus.ppu.fb.copy_from_slice(&crate::pinned::test_frame(2));
        for i in 0..32 {
            nes.bus.ppu.palette[i] = (i as u8 * 5 + 0x0F) & 0x3F;
        }
        b.render(&mut cv, &ctx(&nes, true));
        crate::pinned::check_canvas("bench-running", &cv);
    }

    #[test]
    #[ignore]
    fn render_bench() {
        let mut nes = crate::render_tests::sample_machine(600);
        let mut cv = Canvas::new(1280, 800, Fonts::new());
        let mut b = BenchScreen::new();
        let code = crate::glue::code_of(nes.crc32);
        nes.run_frame();
        let c = BenchCtx { nes: &nes, code: &code, save: "none", rate: 60.0988, host_ms: 0.41, paced_ms: 16.64, audio_underruns: Some(0), running: false };
        b.render(&mut cv, &c);
        let path = crate::render_tests::out_dir().join("D-bench.png");
        cv.save_png(&path).unwrap();
        println!("wrote {}", path.display());
    }
}
