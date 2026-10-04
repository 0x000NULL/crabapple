//! Crabapple's C ABI for the Fruit Basket iOS app: `fb_nes_*`, as specified by
//! fruit-basket-ios `docs/CORE-ABI.md` (v1). This crate is an rlib; the app's one staticlib
//! (`fbcore`) links it next to Strawberry's `gba-ffi` and re-exports the symbols.
//!
//! Every function accepts a NULL core and returns an error or zero. No panic crosses the
//! boundary: each body runs under `catch_unwind`, and a panic poisons the core, so every later
//! call returns `FB_ERR_PANIC` or zero until `fb_nes_destroy`.
//!
//! # Safety
//!
//! The functions are `unsafe` because they take raw pointers. Every pointer must be NULL or valid
//! for the documented length for the duration of the call; a core must come from
//! `fb_nes_create`, not yet destroyed, and be used from one thread at a time. A state buffer
//! goes back through `fb_nes_buffer_free` with the length it was returned with.

#![allow(clippy::missing_safety_doc)] // the shared contract above covers every function

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::{CStr, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};

use nes_core::{Buttons, Cheat, Nes, Options, Region, SCREEN_H, SCREEN_W, Zapper, palette};

pub const ABI_VERSION: u32 = 1;
pub const SAMPLE_RATE: u32 = 48_000;
/// The audio ring keeps at most this many stereo frames (200 ms); older ones are dropped.
pub const AUDIO_CAP: usize = SAMPLE_RATE as usize / 5;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FbStatus {
    Ok = 0,
    ErrArg = 1,
    ErrRom = 2,
    ErrBios = 3,
    ErrState = 4,
    ErrSave = 5,
    ErrPanic = 6,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FbInfo {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub sample_rate: u32,
    pub ports: u32,
}

/// One emulated NES behind an opaque `FbCore*`.
pub struct FbCore {
    nes: Nes,
    poisoned: Cell<bool>,
    /// The game palette for the region (index | emphasis << 6) as RGBA8888.
    lut: Box<[[u8; 4]; 512]>,
    /// The last finished frame, RGBA8888.
    rgba: Vec<[u8; 4]>,
    audio: VecDeque<[i16; 2]>,
    drained: Vec<[i16; 2]>,
    /// Battery RAM changed since the last `sram_read`.
    sram_dirty: Cell<bool>,
}

impl FbCore {
    fn new(nes: Nes) -> FbCore {
        let mut lut = Box::new([[0, 0, 0, 255]; 512]);
        for (dst, [r, g, b]) in lut.iter_mut().zip(palette::table_for(nes.region)) {
            *dst = [r, g, b, 255];
        }
        let mut core = FbCore {
            nes,
            poisoned: Cell::new(false),
            lut,
            rgba: vec![[0; 4]; SCREEN_W * SCREEN_H],
            audio: VecDeque::with_capacity(AUDIO_CAP),
            drained: Vec::with_capacity(1024),
            sram_dirty: Cell::new(false),
        };
        core.convert_frame();
        core
    }

    fn convert_frame(&mut self) {
        for (dst, &p) in self.rgba.iter_mut().zip(self.nes.framebuffer()) {
            *dst = self.lut[(p & 0x1FF) as usize];
        }
    }

    fn run_frame(&mut self) {
        // A jammed CPU still finishes the frame (the PPU keeps going): FB_OK either way.
        self.nes.run_frame();
        self.nes.drain_audio(&mut self.drained);
        self.audio.extend(self.drained.drain(..));
        let excess = self.audio.len().saturating_sub(AUDIO_CAP);
        self.audio.drain(..excess);
        if self.nes.save_dirty() {
            self.sram_dirty.set(true);
        }
        self.convert_frame();
    }

    fn info(&self) -> FbInfo {
        // Exact rationals: NTSC 236.25 MHz/11 / 4 / 89341.5 dots; PAL and Dendy
        // 26.6017125 MHz / 5 / 106392 dots.
        let (fps_num, fps_den) = match self.nes.region {
            Region::Ntsc => (39_375_000, 655_171),
            Region::Pal | Region::Dendy => (322_445, 6_448),
        };
        FbInfo { width: SCREEN_W as u32, height: SCREEN_H as u32, fps_num, fps_den, sample_rate: SAMPLE_RATE, ports: 2 }
    }
}

/// CORE-ABI's mask (GBA order: A B Select Start Right Left Up Down R L) -> the NES report order
/// (A B Select Start Up Down Left Right). R and L are ignored.
pub fn buttons_from_mask(mask: u32) -> Buttons {
    const MAP: [(u32, u8); 8] = [
        (1 << 0, Buttons::A),
        (1 << 1, Buttons::B),
        (1 << 2, Buttons::SELECT),
        (1 << 3, Buttons::START),
        (1 << 4, Buttons::RIGHT),
        (1 << 5, Buttons::LEFT),
        (1 << 6, Buttons::UP),
        (1 << 7, Buttons::DOWN),
    ];
    Buttons(MAP.iter().filter(|(bit, _)| mask & bit != 0).fold(0, |acc, (_, b)| acc | b))
}

/// Run `f` on a live core: `dead` for NULL or a poisoned core, and on a panic (which poisons it).
unsafe fn with_ref<T>(core: *const FbCore, dead: T, f: impl FnOnce(&FbCore) -> T) -> T {
    let Some(c) = (unsafe { core.as_ref() }) else { return dead };
    if c.poisoned.get() {
        return dead;
    }
    match catch_unwind(AssertUnwindSafe(|| f(c))) {
        Ok(v) => v,
        Err(_) => {
            c.poisoned.set(true);
            dead
        }
    }
}

unsafe fn with_mut<T>(core: *mut FbCore, dead: T, f: impl FnOnce(&mut FbCore) -> T) -> T {
    let Some(c) = (unsafe { core.as_mut() }) else { return dead };
    if c.poisoned.get() {
        return dead;
    }
    match catch_unwind(AssertUnwindSafe(|| f(&mut *c))) {
        Ok(v) => v,
        Err(_) => {
            c.poisoned.set(true);
            dead
        }
    }
}

/// The status for a call on `core` that cannot run: NULL is a bad argument, poisoned a panic.
unsafe fn dead_status(core: *const FbCore) -> FbStatus {
    if core.is_null() { FbStatus::ErrArg } else { FbStatus::ErrPanic }
}

/// The status for a bad argument: `FB_ERR_ARG`, or `FB_ERR_PANIC` if the core is poisoned.
unsafe fn bad_arg(core: *const FbCore) -> FbStatus {
    match unsafe { core.as_ref() } {
        Some(c) if c.poisoned.get() => FbStatus::ErrPanic,
        _ => FbStatus::ErrArg,
    }
}

unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() || len == 0 { None } else { Some(unsafe { std::slice::from_raw_parts(ptr, len) }) }
}

#[unsafe(no_mangle)]
pub extern "C" fn fb_nes_abi_version() -> u32 {
    ABI_VERSION
}

/// Create a core from an iNES / NES 2.0 image. `bios` is ignored. The region comes from the
/// header (multi-region and unknown are NTSC).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_create(
    rom: *const u8,
    rom_len: usize,
    _bios: *const u8,
    _bios_len: usize,
    out: *mut FbStatus,
) -> *mut FbCore {
    let (core, status) = match unsafe { bytes(rom, rom_len) } {
        None => (std::ptr::null_mut(), FbStatus::ErrArg),
        Some(rom) => match catch_unwind(|| Nes::new(rom, Options::default()).map(FbCore::new)) {
            Ok(Ok(core)) => (Box::into_raw(Box::new(core)), FbStatus::Ok),
            Ok(Err(_)) => (std::ptr::null_mut(), FbStatus::ErrRom),
            Err(_) => (std::ptr::null_mut(), FbStatus::ErrPanic),
        },
    };
    if let Some(out) = unsafe { out.as_mut() } {
        *out = status;
    }
    core
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_destroy(core: *mut FbCore) {
    if !core.is_null() {
        // Dropping only frees memory; a panic here would be a bug in std.
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(core) })));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_info(core: *const FbCore) -> FbInfo {
    unsafe { with_ref(core, FbInfo::default(), FbCore::info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_reset(core: *mut FbCore) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    unsafe {
        with_mut(core, dead, |c| {
            c.nes.reset();
            FbStatus::Ok
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_run_frame(core: *mut FbCore) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    unsafe {
        with_mut(core, dead, |c| {
            c.run_frame();
            FbStatus::Ok
        })
    }
}

/// 256x240 RGBA8888, row stride 1024 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_framebuffer(core: *const FbCore) -> *const u8 {
    unsafe { with_ref(core, std::ptr::null(), |c| c.rgba.as_ptr().cast::<u8>()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_audio_read(core: *mut FbCore, out: *mut i16, max_frames: usize) -> usize {
    if out.is_null() || max_frames == 0 {
        return 0;
    }
    unsafe {
        with_mut(core, 0, |c| {
            let n = max_frames.min(c.audio.len());
            let dst = std::slice::from_raw_parts_mut(out.cast::<[i16; 2]>(), n);
            for (d, s) in dst.iter_mut().zip(c.audio.drain(..n)) {
                *d = s;
            }
            n
        })
    }
}

/// Ports 0 and 1; other ports are ignored.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_set_input(core: *mut FbCore, port: u32, mask: u32) {
    if port > 1 {
        return;
    }
    unsafe { with_mut(core, (), |c| c.nes.set_buttons(port as usize, buttons_from_mask(mask))) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_sram_size(core: *const FbCore) -> usize {
    unsafe { with_ref(core, 0, |c| c.nes.save_data().map_or(0, |d| d.len())) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_sram_read(core: *const FbCore, out: *mut u8, cap: usize) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    unsafe {
        with_ref(core, 0, |c| {
            let Some(data) = c.nes.save_data() else { return 0 };
            let n = cap.min(data.len());
            std::slice::from_raw_parts_mut(out, n).copy_from_slice(&data[..n]);
            c.sram_dirty.set(false);
            n
        })
    }
}

/// `len` must be the cartridge's save size exactly.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_sram_write(core: *mut FbCore, data: *const u8, len: usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    let Some(data) = (unsafe { bytes(data, len) }) else {
        return unsafe { bad_arg(core) };
    };
    unsafe {
        with_mut(core, dead, |c| match c.nes.save_data() {
            Some(cur) if cur.len() == data.len() => {
                c.nes.load_save(data);
                c.sram_dirty.set(false);
                FbStatus::Ok
            }
            _ => FbStatus::ErrSave,
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_sram_dirty(core: *const FbCore) -> bool {
    unsafe { with_ref(core, false, |c| c.sram_dirty.get()) }
}

/// Crabapple's own versioned state (`NESS`, bincode), without the ROM. Free it with
/// `fb_nes_buffer_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_state_save(core: *mut FbCore, out: *mut *mut u8, out_len: *mut usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    if out.is_null() || out_len.is_null() {
        return unsafe { bad_arg(core) };
    }
    unsafe {
        with_mut(core, dead, |c| {
            let buf = c.nes.save_state().into_boxed_slice();
            *out_len = buf.len();
            *out = Box::into_raw(buf).cast::<u8>();
            FbStatus::Ok
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_state_load(core: *mut FbCore, data: *const u8, len: usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    let Some(data) = (unsafe { bytes(data, len) }) else {
        return unsafe { bad_arg(core) };
    };
    unsafe {
        with_mut(core, dead, |c| match c.nes.load_state(data) {
            Ok(()) => FbStatus::Ok,
            Err(_) => FbStatus::ErrState,
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_buffer_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }
}

/// Zapper on port 2. `x`, `y` in native pixels; -1,-1 (or anything outside 256x240) is
/// off-screen. `present = false` puts the pad back.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_set_zapper(core: *mut FbCore, present: bool, x: i32, y: i32, trigger: bool) {
    let z = present.then_some(Zapper { x, y, trigger });
    unsafe { with_mut(core, (), |c| c.nes.set_zapper(z)) }
}

/// Newline-separated codes, each a Game Genie code, `AAAA:VV`, `AAAA?CC:VV` or a `+` chain of
/// them. An empty string clears them. Returns the number applied; the number skipped goes to
/// `*rejected`. NULL `codes_utf8` changes nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_nes_set_cheats(core: *mut FbCore, codes_utf8: *const c_char, rejected: *mut u32) -> u32 {
    if let Some(r) = unsafe { rejected.as_mut() } {
        *r = 0;
    }
    if codes_utf8.is_null() {
        return 0;
    }
    let text = unsafe { CStr::from_ptr(codes_utf8) }.to_string_lossy();
    let (applied, skipped) = unsafe {
        with_mut(core, (0, 0), |c| {
            let (mut all, mut applied, mut skipped) = (Vec::new(), 0u32, 0u32);
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                match Cheat::parse_list(line) {
                    Ok(codes) => {
                        all.extend(codes);
                        applied += 1;
                    }
                    Err(_) => skipped += 1,
                }
            }
            c.nes.set_cheats(&all);
            (applied, skipped)
        })
    };
    if let Some(r) = unsafe { rejected.as_mut() } {
        *r = skipped;
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_remap() {
        assert_eq!(buttons_from_mask(0x0F).0, Buttons::A | Buttons::B | Buttons::SELECT | Buttons::START);
        assert_eq!(buttons_from_mask(1 << 4).0, Buttons::RIGHT);
        assert_eq!(buttons_from_mask(1 << 5).0, Buttons::LEFT);
        assert_eq!(buttons_from_mask(1 << 6).0, Buttons::UP);
        assert_eq!(buttons_from_mask(1 << 7).0, Buttons::DOWN);
        assert_eq!(buttons_from_mask(0x300).0, 0, "R and L are ignored");
    }

    #[test]
    fn a_poisoned_core_answers_panic_or_zero() {
        // The smallest NROM image: 16 KiB PRG of NOPs, reset vector $8000, 8 KiB CHR.
        let mut rom = b"NES          ".to_vec();
        let mut prg = vec![0xEAu8; 16384];
        prg[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0x80]);
        rom.extend(prg);
        rom.extend(vec![0u8; 8192]);
        unsafe {
            let c = fb_nes_create(rom.as_ptr(), rom.len(), std::ptr::null(), 0, std::ptr::null_mut());
            assert!(!c.is_null());
            assert_eq!(fb_nes_run_frame(c), FbStatus::Ok);
            // A panic inside a body poisons the core.
            assert_eq!(with_mut(c, 0, |_| -> i32 { panic!("test panic") }), 0);
            assert_eq!(fb_nes_run_frame(c), FbStatus::ErrPanic);
            assert_eq!(fb_nes_reset(c), FbStatus::ErrPanic);
            assert_eq!(fb_nes_state_load(c, std::ptr::null(), 0), FbStatus::ErrPanic);
            assert!(fb_nes_framebuffer(c).is_null());
            assert_eq!(fb_nes_info(c), FbInfo::default());
            fb_nes_destroy(c);
        }
    }

    #[test]
    fn fps_rationals_match_the_timing() {
        for (num, den, want) in [(39_375_000f64, 655_171f64, 60.098_8), (322_445.0, 6_448.0, 50.007_0)] {
            assert!((num / den - want).abs() < 1e-3, "{num}/{den}");
        }
    }
}
