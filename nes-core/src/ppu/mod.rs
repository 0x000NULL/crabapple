//! The 2C02 PPU, one dot per `tick` (nesdev wiki "PPU rendering", "PPU scrolling",
//! "PPU sprite evaluation", "PPU registers").
//!
//! Contract with the bus: the bus calls `tick` once per PPU dot, interleaved with CPU cycles by the
//! master clock (see `bus.rs`), and calls `read_reg`/`write_reg` between dots, so a register
//! access sees the exact dot it lands on. `nmi_line` is the level of /NMI (VBL flag AND the
//! NMI-enable bit). `frame_done` latches when VBlank starts (scanline 241, dot 1).
//!
//! Output: `fb` holds 256x240 palette indices (6 bits, grayscale already applied) with the three
//! emphasis bits from PPUMASK in bits 6-8. The frontend turns them into colours.

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

use crate::cart::Region;
use crate::mappers::Mapper;

pub const SCREEN_W: usize = 256;
pub const SCREEN_H: usize = 240;

/// Dots from a $2007 read until its buffer refill lands.
const FILL_DOTS: u8 = 4;

/// Frames (~600 ms) after which an un-refreshed open-bus bit decays to 0.
const DECAY_FRAMES: u32 = 36;

/// Dots from a $2001 write to the PPU seeing its rendering bits (the write's own dot counts).
const RENDER_DELAY: u8 = 3;

#[derive(Clone)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Ppu {
    pub ctrl: u8,
    pub mask: u8,
    /// PPUMASK's rendering bits (3-4) as the PPU sees them: a write reaches them RENDER_DELAY
    /// dots later ("toggling rendering takes effect approximately 3-4 dots after the write").
    render_mask: u8,
    mask_pending: Option<(u8, u8)>,
    vbl: bool,
    sprite0_hit: bool,
    overflow: bool,
    pub oam_addr: u8,
    #[cfg_attr(feature = "savestate", serde(with = "crate::state::bytes_arr"))]
    pub oam: [u8; 256],
    sec_oam: [u8; 32],
    #[cfg_attr(feature = "savestate", serde(with = "crate::state::bytes_box"))]
    pub ciram: Box<[u8; 0x800]>,
    pub palette: [u8; 32],

    // Loopy registers.
    pub v: u16,
    pub t: u16,
    pub fine_x: u8,
    pub w: bool,
    read_buf: u8,
    /// Pending $2007 buffer refill: (address, dots left).
    fill: Option<(u16, u8)>,

    // Open bus (the PPU's I/O data latch) and per-bit refresh frame.
    io_db: u8,
    decay: [u32; 8],

    // Position.
    pub scanline: i32,
    pub dot: u32,
    pub frame: u64,
    odd: bool,
    pre_line: i32,
    vbl_line: i32,
    region: Region,
    /// $2002 was read one dot before VBL would set: don't set it this frame.
    suppress_vbl: bool,
    /// Dots since power-on, mod 3, at the start of this frame: where the colour subcarrier
    /// (8 phases of 12 per dot) stands, for an NTSC composite filter. Not saved (cosmetic).
    #[cfg_attr(feature = "savestate", serde(skip))]
    phase3: u8,
    #[cfg_attr(feature = "savestate", serde(skip))]
    short_frame: bool,

    // Background pipeline.
    nt_latch: u8,
    at_latch: u8,
    bg_lo: u8,
    bg_hi: u8,
    sh_lo: u16,
    sh_hi: u16,
    sh_at_lo: u16,
    sh_at_hi: u16,

    // Sprite evaluation (per dot) and the eight sprite units for the line being drawn.
    eval_addr: u8,
    eval_latch: u8,
    eval_found: u8,
    eval_copy: u8,
    eval_state: u8,
    eval_has0: bool,
    line_has0: bool,
    spr_count: u8,
    spr_lo: [u8; 8],
    spr_hi: [u8; 8],
    spr_attr: [u8; 8],
    spr_x: [u8; 8],
    /// Sprite unit mode: drawing (counter reached zero) or counting.
    spr_drawing: [bool; 8],

    #[cfg_attr(feature = "savestate", serde(skip, default = "blank_fb"))]
    pub fb: Box<[u16]>,
    pub frame_done: bool,
    /// Set by the bus when it wants the NMI line state; mirrors `vbl && ctrl.7`.
    pub nmi_out: bool,
}

#[cfg(feature = "savestate")]
fn blank_fb() -> Box<[u16]> {
    vec![0; SCREEN_W * SCREEN_H].into_boxed_slice()
}

const EVAL_SCAN: u8 = 0;
const EVAL_COPY: u8 = 1;
const EVAL_OVERFLOW: u8 = 2;
const EVAL_DONE: u8 = 3;

impl Ppu {
    pub fn new(region: Region) -> Self {
        let (pre_line, vbl_line) = match region {
            Region::Ntsc => (261, 241),
            Region::Pal => (311, 241),
            Region::Dendy => (311, 291),
        };
        Ppu {
            ctrl: 0,
            mask: 0,
            render_mask: 0,
            mask_pending: None,
            vbl: false,
            sprite0_hit: false,
            overflow: false,
            oam_addr: 0,
            oam: [0; 256],
            sec_oam: [0xFF; 32],
            ciram: Box::new([0; 0x800]),
            palette: [0; 32],
            v: 0,
            t: 0,
            fine_x: 0,
            w: false,
            read_buf: 0,
            fill: None,
            io_db: 0,
            decay: [0; 8],
            scanline: 0,
            dot: 0,
            frame: 0,
            odd: false,
            pre_line,
            vbl_line,
            region,
            suppress_vbl: false,
            phase3: 0,
            short_frame: false,
            nt_latch: 0,
            at_latch: 0,
            bg_lo: 0,
            bg_hi: 0,
            sh_lo: 0,
            sh_hi: 0,
            sh_at_lo: 0,
            sh_at_hi: 0,
            eval_addr: 0,
            eval_latch: 0,
            eval_found: 0,
            eval_copy: 0,
            eval_state: EVAL_DONE,
            eval_has0: false,
            line_has0: false,
            spr_count: 0,
            spr_lo: [0; 8],
            spr_hi: [0; 8],
            spr_attr: [0; 8],
            spr_x: [0xFF; 8],
            spr_drawing: [false; 8],
            fb: vec![0; SCREEN_W * SCREEN_H].into_boxed_slice(),
            frame_done: false,
            nmi_out: false,
        }
    }

    pub fn region(&self) -> Region {
        self.region
    }

    /// Soft reset: the reset line clears PPUCTRL/PPUMASK, the write toggle and the read buffer.
    pub fn reset(&mut self) {
        self.ctrl = 0;
        self.mask = 0;
        self.render_mask = 0;
        self.mask_pending = None;
        self.w = false;
        self.read_buf = 0;
        self.update_nmi();
    }

    #[inline]
    pub fn rendering(&self) -> bool {
        self.render_mask & 0x18 != 0
    }

    #[inline]
    fn update_nmi(&mut self) {
        self.nmi_out = self.vbl && self.ctrl & 0x80 != 0;
    }

    #[inline]
    fn sprite_h(&self) -> u8 {
        if self.ctrl & 0x20 != 0 {
            16
        } else {
            8
        }
    }

    // ---- open bus -------------------------------------------------------------------------------

    fn refresh(&mut self, v: u8, bits: u8) {
        self.io_db = (self.io_db & !bits) | (v & bits);
        let f = self.frame as u32;
        for b in 0..8 {
            if bits & (1 << b) != 0 {
                self.decay[b] = f;
            }
        }
    }

    fn decay_tick(&mut self) {
        let f = self.frame as u32;
        for b in 0..8 {
            if self.io_db & (1 << b) != 0 && f.wrapping_sub(self.decay[b]) >= DECAY_FRAMES {
                self.io_db &= !(1 << b);
            }
        }
    }

    // ---- registers ------------------------------------------------------------------------------

    pub fn read_reg(&mut self, reg: u16, mapper: &mut dyn Mapper) -> u8 {
        match reg & 7 {
            2 => {
                // VBL is latched when M2 rises, the sprite flags only when it falls, ~1.9 dots
                // later (AccuracyCoin "$2002 flag timing"): a read whose next dot clears them
                // (pre-render dot 1) already sees them clear.
                let flags_clearing = self.scanline == self.pre_line && self.dot == 1;
                let sprite = if flags_clearing { 0 } else { (self.sprite0_hit as u8) << 6 | (self.overflow as u8) << 5 };
                let v = (self.vbl as u8) << 7 | sprite;
                // One dot before VBL sets: the flag reads clear and stays clear this frame.
                if self.scanline == self.vbl_line && self.dot == 1 {
                    self.suppress_vbl = true;
                }
                self.vbl = false;
                self.w = false;
                self.update_nmi();
                self.refresh(v, 0xE0);
                self.io_db
            }
            4 => {
                let v = self.oam_buffer();
                self.refresh(v, 0xFF);
                v
            }
            7 => {
                let addr = self.v & 0x3FFF;
                let v = if addr >= 0x3F00 {
                    // Palette reads are immediate; the buffer gets the nametable byte "under" it.
                    let p = self.palette_read(addr);
                    self.read_buf = mapper.ppu_read(addr - 0x1000, &mut self.ciram);
                    self.refresh(p, 0x3F);
                    self.io_db
                } else {
                    // The buffer refill is an internal fetch that completes a few dots later, from
                    // whatever address is on the bus then. A second read before that returns the
                    // stale buffer again and moves the fetch to its own address
                    // (dmc_dma_during_read4/double_2007_read).
                    let out = self.read_buf;
                    self.fill = Some((addr, FILL_DOTS));
                    self.refresh(out, 0xFF);
                    out
                };
                self.increment_after_access(mapper);
                v
            }
            _ => self.io_db,
        }
    }

    /// What a $2004 read returns: OAM at OAMADDR, except while rendering, when it is the PPU's OAM
    /// buffer as of the last completed dot. That is $FF during the secondary-OAM clear (1-64), the
    /// evaluation reads (65-256), the secondary-OAM bytes each sprite-fetch slot reads (Y, tile,
    /// attribute, then X four times, 257-320), and OAM2[0] for 321-340.
    fn oam_buffer(&self) -> u8 {
        if !self.rendering() || !self.visible_or_pre() {
            return self.oam[self.oam_addr as usize];
        }
        let d = if self.dot == 0 { 340 } else { self.dot - 1 };
        let pre = self.scanline == self.pre_line;
        match d {
            1..=64 if !pre => 0xFF,
            65..=256 if !pre => self.eval_latch,
            257..=320 => {
                let i = ((d - 257) / 8) as usize;
                let p = ((d - 257) % 8).min(3) as usize;
                self.sec_oam[i * 4 + p]
            }
            321..=340 | 0 => self.sec_oam[0],
            _ => self.oam[self.oam_addr as usize],
        }
    }

    /// Side-effect-free register view for the debugger.
    pub fn peek_reg(&self, reg: u16) -> u8 {
        match reg & 7 {
            2 => (self.vbl as u8) << 7 | (self.sprite0_hit as u8) << 6 | (self.overflow as u8) << 5 | (self.io_db & 0x1F),
            4 => self.oam[self.oam_addr as usize],
            _ => self.io_db,
        }
    }

    pub fn write_reg(&mut self, reg: u16, v: u8, mapper: &mut dyn Mapper) {
        self.refresh(v, 0xFF);
        match reg & 7 {
            0 => {
                self.ctrl = v;
                self.t = (self.t & !0x0C00) | ((v as u16 & 3) << 10);
                self.update_nmi();
            }
            1 => {
                self.mask = v;
                self.mask_pending = Some((v & 0x18, RENDER_DELAY));
            }
            3 => self.oam_addr = v,
            4 => {
                if self.rendering() && self.visible_or_pre() {
                    // Writes during rendering don't land; they bump the high six bits of OAMADDR and
                    // clear the low two (AccuracyCoin "Address $2004 behavior" A).
                    self.oam_addr = self.oam_addr.wrapping_add(4) & 0xFC;
                } else {
                    let v = if self.oam_addr & 3 == 2 { v & 0xE3 } else { v };
                    self.oam[self.oam_addr as usize] = v;
                    self.oam_addr = self.oam_addr.wrapping_add(1);
                }
            }
            5 => {
                if !self.w {
                    self.t = (self.t & !0x001F) | (v as u16 >> 3);
                    self.fine_x = v & 7;
                } else {
                    self.t = (self.t & !0x73E0) | ((v as u16 & 0x07) << 12) | ((v as u16 & 0xF8) << 2);
                }
                self.w = !self.w;
            }
            6 => {
                if !self.w {
                    self.t = (self.t & 0x00FF) | ((v as u16 & 0x3F) << 8);
                } else {
                    self.t = (self.t & 0x7F00) | v as u16;
                    self.v = self.t;
                    if !(self.rendering() && self.visible_or_pre()) {
                        mapper.ppu_addr(self.v & 0x3FFF);
                    }
                }
                self.w = !self.w;
            }
            7 => {
                let addr = self.v & 0x3FFF;
                if addr >= 0x3F00 {
                    self.palette_write(addr, v);
                } else {
                    mapper.ppu_write(addr, v, &mut self.ciram);
                }
                self.increment_after_access(mapper);
            }
            _ => {}
        }
    }

    fn increment_after_access(&mut self, mapper: &mut dyn Mapper) {
        if self.rendering() && self.visible_or_pre() {
            // During rendering the access glitches both scroll counters.
            self.inc_coarse_x();
            self.inc_y();
        } else {
            self.v = (self.v + if self.ctrl & 4 != 0 { 32 } else { 1 }) & 0x7FFF;
            mapper.ppu_addr(self.v & 0x3FFF);
        }
    }

    #[inline]
    fn palette_index(addr: u16) -> usize {
        let i = (addr & 0x1F) as usize;
        if i & 0x13 == 0x10 {
            i & 0x0F
        } else {
            i
        }
    }

    pub fn palette_read(&self, addr: u16) -> u8 {
        let p = self.palette[Self::palette_index(addr)] & 0x3F;
        if self.mask & 1 != 0 {
            p & 0x30
        } else {
            p
        }
    }

    fn palette_write(&mut self, addr: u16, v: u8) {
        self.palette[Self::palette_index(addr)] = v & 0x3F;
    }

    #[inline]
    fn visible_or_pre(&self) -> bool {
        self.scanline < 240 || self.scanline == self.pre_line
    }

    // ---- scroll counters ------------------------------------------------------------------------

    #[inline]
    fn inc_coarse_x(&mut self) {
        if self.v & 0x001F == 31 {
            self.v &= !0x001F;
            self.v ^= 0x0400;
        } else {
            self.v += 1;
        }
    }

    #[inline]
    fn inc_y(&mut self) {
        if self.v & 0x7000 != 0x7000 {
            self.v += 0x1000;
        } else {
            self.v &= !0x7000;
            let mut y = (self.v & 0x03E0) >> 5;
            if y == 29 {
                y = 0;
                self.v ^= 0x0800;
            } else if y == 31 {
                y = 0;
            } else {
                y += 1;
            }
            self.v = (self.v & !0x03E0) | (y << 5);
        }
    }

    // ---- the dot --------------------------------------------------------------------------------

    pub fn tick(&mut self, mapper: &mut dyn Mapper) {
        if let Some((m, d)) = self.mask_pending {
            if d <= 1 {
                self.render_mask = m;
                self.mask_pending = None;
            } else {
                self.mask_pending = Some((m, d - 1));
            }
        }
        if let Some((addr, d)) = self.fill {
            if d <= 1 {
                self.read_buf = mapper.ppu_read(addr, &mut self.ciram);
                self.fill = None;
            } else {
                self.fill = Some((addr, d - 1));
            }
        }
        let line = self.scanline;
        let dot = self.dot;
        let visible = line < 240;
        let pre = line == self.pre_line;
        let render = self.rendering();

        if (visible || pre) && render {
            if (2..=257).contains(&dot) || (322..=337).contains(&dot) {
                self.sh_lo <<= 1;
                self.sh_hi <<= 1;
                self.sh_at_lo <<= 1;
                self.sh_at_hi <<= 1;
            }
            if visible && (1..=256).contains(&dot) {
                self.pixel();
            }
            self.bg_fetch(mapper, dot);
            if visible {
                self.sprite_eval(dot);
            }
            if (257..=320).contains(&dot) {
                self.oam_addr = 0;
                self.sprite_fetch(mapper, dot);
            }
            if pre && (280..=304).contains(&dot) {
                self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
            }
        } else if visible && (1..=256).contains(&dot) {
            self.pixel_off();
            self.sprite_units((dot - 1) as usize, false, 0);
        }
        if render && dot == 339 && (visible || pre) {
            self.spr_drawing = [false; 8];
        }

        if line == self.vbl_line && dot == 1 {
            if !self.suppress_vbl {
                self.vbl = true;
            }
            self.suppress_vbl = false;
            self.update_nmi();
            self.frame_done = true;
        }
        if pre && dot == 1 {
            self.vbl = false;
            self.sprite0_hit = false;
            self.overflow = false;
            self.update_nmi();
        }

        // Advance.
        self.dot += 1;
        // NTSC: with rendering on, odd frames skip the last dot of the pre-render line. The
        // decision uses rendering as the PPU sees it at dot 340, i.e. a $2001 write still in its
        // RENDER_DELAY that lands on dot 340 counts (ppu_vbl_nmi 10-even_odd_timing).
        let render_at_340 = match self.mask_pending {
            Some((m, d)) if d <= 1 => m & 0x18 != 0,
            _ => self.rendering(),
        };
        if pre && self.dot == 340 && self.odd && render_at_340 && self.region == Region::Ntsc {
            self.dot = 341;
            self.short_frame = true;
        }
        if self.dot > 340 {
            self.dot = 0;
            self.scanline += 1;
            if self.scanline > self.pre_line {
                self.scanline = 0;
                self.frame += 1;
                self.odd = !self.odd;
                let dots = (self.pre_line as u32 + 1) * 341 - self.short_frame as u32;
                self.phase3 = ((self.phase3 as u32 + dots) % 3) as u8;
                self.short_frame = false;
                self.decay_tick();
            }
        }
    }

    /// Dots since power-on mod 3 at the start of the current frame (the subcarrier phase of
    /// the picture `fb` holds once the frame is done: 8 phases of 12 per dot).
    pub fn video_phase(&self) -> u8 {
        self.phase3
    }

    fn bg_fetch(&mut self, mapper: &mut dyn Mapper, dot: u32) {
        let fetch_dot = (1..=256).contains(&dot) || (321..=336).contains(&dot);
        if fetch_dot {
            match dot & 7 {
                1 => {
                    if dot != 1 && dot != 321 {
                        self.reload_shifters();
                    }
                    self.nt_latch = mapper.ppu_read(0x2000 | (self.v & 0x0FFF), &mut self.ciram);
                }
                3 => {
                    let v = self.v;
                    let a = 0x23C0 | (v & 0x0C00) | ((v >> 4) & 0x38) | ((v >> 2) & 0x07);
                    let at = mapper.ppu_read(a, &mut self.ciram);
                    let shift = ((v >> 4) & 4) | (v & 2);
                    self.at_latch = (at >> shift) & 3;
                }
                5 => {
                    let a = self.bg_pattern_addr();
                    self.bg_lo = mapper.ppu_read(a, &mut self.ciram);
                }
                7 => {
                    let a = self.bg_pattern_addr() + 8;
                    self.bg_hi = mapper.ppu_read(a, &mut self.ciram);
                }
                0 => {
                    self.inc_coarse_x();
                    if dot == 256 {
                        self.inc_y();
                    }
                }
                _ => {}
            }
        } else if dot == 257 {
            self.reload_shifters();
            self.v = (self.v & !0x041F) | (self.t & 0x041F);
        } else if dot == 337 || dot == 339 {
            if dot == 337 {
                self.reload_shifters();
            }
            // Two unused nametable fetches at the end of the line (MMC5 counts them).
            self.nt_latch = mapper.ppu_read(0x2000 | (self.v & 0x0FFF), &mut self.ciram);
        }
    }

    #[inline]
    fn bg_pattern_addr(&self) -> u16 {
        let table = if self.ctrl & 0x10 != 0 { 0x1000 } else { 0 };
        table | (self.nt_latch as u16) << 4 | ((self.v >> 12) & 7)
    }

    #[inline]
    fn reload_shifters(&mut self) {
        self.sh_lo = (self.sh_lo & 0xFF00) | self.bg_lo as u16;
        self.sh_hi = (self.sh_hi & 0xFF00) | self.bg_hi as u16;
        self.sh_at_lo = (self.sh_at_lo & 0xFF00) | if self.at_latch & 1 != 0 { 0xFF } else { 0 };
        self.sh_at_hi = (self.sh_at_hi & 0xFF00) | if self.at_latch & 2 != 0 { 0xFF } else { 0 };
    }

    /// Per-dot sprite evaluation for the next line (dots 1-256 of a visible line).
    fn sprite_eval(&mut self, dot: u32) {
        if (1..=64).contains(&dot) {
            // Secondary OAM clear: a write of $FF every even dot.
            self.eval_latch = 0xFF;
            if dot & 1 == 0 {
                self.sec_oam[(dot as usize >> 1) - 1] = 0xFF;
            }
            return;
        }
        if !(65..=256).contains(&dot) {
            return;
        }
        if dot == 65 {
            self.eval_addr = self.oam_addr;
            self.eval_found = 0;
            self.eval_copy = 0;
            self.eval_state = EVAL_SCAN;
            self.eval_has0 = false;
        }
        if dot & 1 == 1 {
            self.eval_latch = self.oam[self.eval_addr as usize];
            return;
        }
        let h = self.sprite_h() as i32;
        let in_range = |y: u8| {
            let row = self.scanline - y as i32;
            (0..h).contains(&row)
        };
        let latch = self.eval_latch;
        match self.eval_state {
            EVAL_SCAN => {
                let slot = self.eval_found as usize * 4;
                self.sec_oam[slot] = latch;
                if in_range(latch) {
                    if dot == 66 {
                        self.eval_has0 = true;
                    }
                    self.eval_copy = 1;
                    self.eval_state = EVAL_COPY;
                    self.eval_addr = self.eval_addr.wrapping_add(1);
                } else {
                    self.advance_n();
                }
            }
            EVAL_COPY => {
                let slot = self.eval_found as usize * 4 + self.eval_copy as usize;
                self.sec_oam[slot] = latch;
                self.eval_copy += 1;
                self.eval_addr = self.eval_addr.wrapping_add(1);
                if self.eval_copy == 4 {
                    self.eval_found += 1;
                    if self.eval_addr < 4 {
                        // n wrapped past sprite 63
                        self.eval_state = EVAL_DONE;
                    } else if self.eval_found == 8 {
                        self.eval_state = EVAL_OVERFLOW;
                    } else {
                        self.eval_state = EVAL_SCAN;
                    }
                }
            }
            EVAL_OVERFLOW => {
                if self.eval_copy > 0 && self.eval_copy < 4 {
                    // Reading the three bytes after an overflowing sprite's Y.
                    self.eval_copy += 1;
                    self.eval_addr = self.eval_addr.wrapping_add(1);
                    if self.eval_copy == 4 {
                        self.eval_state = EVAL_DONE;
                    }
                } else if in_range(latch) {
                    self.overflow = true;
                    self.eval_copy = 1;
                    self.eval_addr = self.eval_addr.wrapping_add(1);
                } else {
                    // The hardware bug: n and m both increment (m without carry into n).
                    let n = (self.eval_addr >> 2).wrapping_add(1) & 0x3F;
                    let m = (self.eval_addr.wrapping_add(1)) & 3;
                    if n == 0 {
                        self.eval_state = EVAL_DONE;
                    }
                    self.eval_addr = n << 2 | m;
                }
            }
            _ => {
                self.eval_addr = self.eval_addr.wrapping_add(4);
            }
        }
    }

    #[inline]
    fn advance_n(&mut self) {
        let next = self.eval_addr.wrapping_add(4);
        if next < self.eval_addr || (self.eval_addr >> 2) == 63 {
            self.eval_state = EVAL_DONE;
        }
        self.eval_addr = next;
    }

    /// Dots 257-320: eight 8-dot slots fetching each sprite's pattern for the next line. Each fetch
    /// drives its address on the first dot of its pair (257/259 garbage nametable, 261 pattern low,
    /// 263 pattern high), which is when MMC3 sees A12 rise.
    fn sprite_fetch(&mut self, mapper: &mut dyn Mapper, dot: u32) {
        let i = ((dot - 257) / 8) as usize;
        let phase = (dot - 257) % 8;
        let pre = self.scanline == self.pre_line;
        if dot == 257 {
            // The pre-render line has no evaluation, but it still fetches whatever secondary OAM
            // holds (from line 239, or from before forced blanking), with the in-range check
            // done against line (pre_line & 255) = 5. So a sprite can be drawn on scanline 0
            // (AccuracyCoin "Sprites On Scanline 0").
            self.spr_count = if pre { 8 } else { self.eval_found };
            self.line_has0 = self.eval_has0;
        }
        let y = self.sec_oam[i * 4];
        let tile = self.sec_oam[i * 4 + 1];
        let attr = self.sec_oam[i * 4 + 2];
        let x = self.sec_oam[i * 4 + 3];
        match phase {
            0 => {
                mapper.ppu_read(0x2000 | (self.v & 0x0FFF), &mut self.ciram);
            }
            2 => {
                mapper.ppu_read(0x2000 | (self.v & 0x0FFF), &mut self.ciram);
            }
            4 | 6 => {
                let h = self.sprite_h() as u16;
                let line = if pre { self.scanline as u16 & 0xFF } else { self.scanline as u16 };
                let in_range = line.wrapping_sub(y as u16) < h;
                let mut row = line.wrapping_sub(y as u16) & (h - 1);
                if attr & 0x80 != 0 {
                    row = h - 1 - row;
                }
                let addr = if h == 16 {
                    let table = (tile as u16 & 1) << 12;
                    let t = (tile as u16 & 0xFE) + (row >> 3);
                    table | t << 4 | (row & 7)
                } else {
                    let table = if self.ctrl & 0x08 != 0 { 0x1000 } else { 0 };
                    table | (tile as u16) << 4 | (row & 7)
                } + if phase == 6 { 8 } else { 0 };
                let mut b = mapper.ppu_read(addr, &mut self.ciram);
                if (i as u8) >= self.spr_count || (pre && !in_range) {
                    b = 0; // empty slot: the fetch happens, the unit stays transparent
                }
                if attr & 0x40 != 0 {
                    b = b.reverse_bits();
                }
                if phase == 4 {
                    self.spr_lo[i] = b;
                } else {
                    self.spr_hi[i] = b;
                    self.spr_attr[i] = attr;
                    self.spr_x[i] = x;
                }
            }
            _ => {}
        }
    }

    fn pixel(&mut self) {
        let x = (self.dot - 1) as usize;
        let mask = self.mask;
        let mut bg = 0u8;
        if mask & 0x08 != 0 && (x >= 8 || mask & 0x02 != 0) {
            let bit = 15 - self.fine_x as u16;
            let p = ((self.sh_lo >> bit) & 1) | ((self.sh_hi >> bit) & 1) << 1;
            if p != 0 {
                let a = ((self.sh_at_lo >> bit) & 1) | ((self.sh_at_hi >> bit) & 1) << 1;
                bg = (a as u8) << 2 | p as u8;
            }
        }
        let (spr, behind) = self.sprite_units(x, true, bg);
        let idx = if spr != 0 && (bg & 3 == 0 || !behind) { spr } else if bg & 3 != 0 { bg } else { 0 };
        let color = self.palette_read(0x3F00 | idx as u16);
        self.put(x, color);
    }

    /// The eight sprite units for pixel `x`. Each has an X down-counter and two pattern shift
    /// registers (MSB first), in one of two modes: counting, or drawing once the counter reaches
    /// zero. Counters run on every visible dot, but the shifters only move while rendering is on.
    /// Dot 339 with rendering on puts every unit back into counting mode, so stale pattern data
    /// can draw as soon as rendering resumes (AccuracyCoin "Stale Sprite Shift Registers" 2-5).
    /// Returns the winning sprite pixel (palette index or 0) and its behind-background flag.
    fn sprite_units(&mut self, x: usize, render: bool, bg: u8) -> (u8, bool) {
        let show = render && self.mask & 0x10 != 0 && (x >= 8 || self.mask & 0x04 != 0);
        let mut spr = 0u8;
        let mut behind = false;
        for i in 0..8 {
            if !self.spr_drawing[i] {
                if self.spr_x[i] == 0 {
                    self.spr_drawing[i] = true;
                } else {
                    self.spr_x[i] -= 1;
                    continue;
                }
            }
            if !render {
                continue;
            }
            let p = (self.spr_lo[i] >> 7) | (self.spr_hi[i] >> 7) << 1;
            self.spr_lo[i] <<= 1;
            self.spr_hi[i] <<= 1;
            if show && spr == 0 && p != 0 {
                if i == 0 && self.line_has0 && bg & 3 != 0 && x != 255 {
                    self.sprite0_hit = true;
                }
                spr = 0x10 | (self.spr_attr[i] & 3) << 2 | p;
                behind = self.spr_attr[i] & 0x20 != 0;
            }
        }
        (spr, behind)
    }

    /// Rendering disabled: the backdrop, or the palette entry v points at ("background palette hack").
    fn pixel_off(&mut self) {
        let x = (self.dot - 1) as usize;
        let addr = self.v & 0x3FFF;
        let color = if addr >= 0x3F00 { self.palette_read(addr) } else { self.palette_read(0x3F00) };
        self.put(x, color);
    }

    #[inline]
    fn put(&mut self, x: usize, color: u8) {
        let emph = ((self.mask >> 5) as u16) << 6;
        self.fb[self.scanline as usize * SCREEN_W + x] = color as u16 | emph;
    }
}
