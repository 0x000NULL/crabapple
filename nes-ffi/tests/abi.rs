//! CORE-ABI v1 tests 1-6 (fruit-basket-ios docs/CORE-ABI.md) through the C functions, on test
//! ROMs from `NES_TESTS_DIR`. Skips when it is unset, unless `NES_TESTS_REQUIRED=1`.

use std::ffi::CString;
use std::path::PathBuf;

use nes_ffi::*;

fn load_rom(rel: &str) -> Option<Vec<u8>> {
    let Some(dir) = std::env::var_os("NES_TESTS_DIR").filter(|p| !p.is_empty()).map(PathBuf::from) else {
        let msg = "skipped: NES_TESTS_DIR not set (run scripts/fetch-tests.ps1)";
        if std::env::var("NES_TESTS_REQUIRED").is_ok_and(|v| v == "1") {
            panic!("{msg}");
        }
        eprintln!("{msg}");
        return None;
    };
    let path = dir.join(rel);
    Some(std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

const NESTEST: &str = "nes-test-roms/other/nestest.nes";
/// NROM with the battery bit set: 8 KiB of save RAM at $6000.
const BATTERY: &str = "nes-test-roms/other/minipack.nes";

struct Core(*mut FbCore);

impl Core {
    fn new(rom: &[u8]) -> Core {
        let mut st = FbStatus::ErrPanic;
        let p = unsafe { fb_nes_create(rom.as_ptr(), rom.len(), std::ptr::null(), 0, &mut st) };
        assert_eq!(st, FbStatus::Ok);
        assert!(!p.is_null());
        Core(p)
    }

    fn frames(&self, n: usize) {
        for _ in 0..n {
            assert_eq!(unsafe { fb_nes_run_frame(self.0) }, FbStatus::Ok);
        }
    }

    fn frame(&self) -> &[u8] {
        let p = unsafe { fb_nes_framebuffer(self.0) };
        assert!(!p.is_null());
        unsafe { std::slice::from_raw_parts(p, 256 * 240 * 4) }
    }

    fn hash(&self) -> u64 {
        // FNV-1a: enough to tell frames apart.
        self.frame().iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    }

    fn save(&self) -> Vec<u8> {
        let (mut p, mut n) = (std::ptr::null_mut(), 0usize);
        assert_eq!(unsafe { fb_nes_state_save(self.0, &mut p, &mut n) }, FbStatus::Ok);
        let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
        unsafe { fb_nes_buffer_free(p, n) };
        v
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe { fb_nes_destroy(self.0) };
    }
}

#[test]
fn t1_null_safety() {
    let n = std::ptr::null_mut::<FbCore>();
    let mut st = FbStatus::Ok;
    unsafe {
        assert_eq!(fb_nes_abi_version(), 1);
        assert!(fb_nes_create(std::ptr::null(), 0, std::ptr::null(), 0, &mut st).is_null());
        assert_eq!(st, FbStatus::ErrArg);
        assert!(fb_nes_create(std::ptr::null(), 0, std::ptr::null(), 0, std::ptr::null_mut()).is_null());
        fb_nes_destroy(n);
        assert_eq!(fb_nes_info(n), FbInfo::default());
        assert_eq!(fb_nes_reset(n), FbStatus::ErrArg);
        assert_eq!(fb_nes_run_frame(n), FbStatus::ErrArg);
        assert!(fb_nes_framebuffer(n).is_null());
        let mut pcm = [0i16; 8];
        assert_eq!(fb_nes_audio_read(n, pcm.as_mut_ptr(), 4), 0);
        assert_eq!(fb_nes_audio_read(n, std::ptr::null_mut(), 4), 0);
        fb_nes_set_input(n, 0, 0xFF);
        assert_eq!(fb_nes_sram_size(n), 0);
        let mut buf = [0u8; 16];
        assert_eq!(fb_nes_sram_read(n, buf.as_mut_ptr(), buf.len()), 0);
        assert_eq!(fb_nes_sram_write(n, buf.as_ptr(), buf.len()), FbStatus::ErrArg);
        assert!(!fb_nes_sram_dirty(n));
        let (mut p, mut len) = (std::ptr::null_mut(), 0usize);
        assert_eq!(fb_nes_state_save(n, &mut p, &mut len), FbStatus::ErrArg);
        assert_eq!(fb_nes_state_load(n, buf.as_ptr(), buf.len()), FbStatus::ErrArg);
        fb_nes_buffer_free(std::ptr::null_mut(), 0);
        fb_nes_set_zapper(n, true, 10, 10, true);
        let codes = CString::new("SXIOPO").unwrap();
        let mut rej = 7u32;
        assert_eq!(fb_nes_set_cheats(n, codes.as_ptr(), &mut rej), 0);
        assert_eq!(fb_nes_set_cheats(n, std::ptr::null(), std::ptr::null_mut()), 0);
    }
    // NULL arguments on a live core.
    let Some(rom) = load_rom(NESTEST) else { return };
    let c = Core::new(&rom);
    unsafe {
        assert_eq!(fb_nes_sram_write(c.0, std::ptr::null(), 0), FbStatus::ErrArg);
        assert_eq!(fb_nes_state_save(c.0, std::ptr::null_mut(), std::ptr::null_mut()), FbStatus::ErrArg);
        assert_eq!(fb_nes_state_load(c.0, std::ptr::null(), 0), FbStatus::ErrArg);
        assert_eq!(fb_nes_audio_read(c.0, std::ptr::null_mut(), 100), 0);
        assert_eq!(fb_nes_sram_read(c.0, std::ptr::null_mut(), 100), 0);
    }
}

#[test]
fn t2_create_and_run_120_frames() {
    let Some(rom) = load_rom(NESTEST) else { return };
    let c = Core::new(&rom);
    let info = unsafe { fb_nes_info(c.0) };
    assert_eq!(
        info,
        FbInfo { width: 256, height: 240, fps_num: 39_375_000, fps_den: 655_171, sample_rate: 48_000, ports: 2 }
    );
    c.frames(120);
    let f = c.frame();
    assert_eq!(f.len(), (info.width * info.height * 4) as usize);
    let (px, _) = f.as_chunks::<4>();
    assert!(px.iter().all(|p| p[3] == 255), "A = 255 throughout");
    assert!(px.iter().any(|p| *p != px[0]), "nestest's menu is on screen");
    // Input reaches the pad: nestest's menu moves with Down (bit 7) and the frame changes.
    let before = c.hash();
    unsafe { fb_nes_set_input(c.0, 0, 1 << 7) };
    c.frames(10);
    unsafe { fb_nes_set_input(c.0, 0, 0) };
    c.frames(10);
    assert_ne!(c.hash(), before, "Down moved the cursor");
    assert_eq!(unsafe { fb_nes_reset(c.0) }, FbStatus::Ok);
    c.frames(5);
}

#[test]
fn t3_audio_rate() {
    let Some(rom) = load_rom(NESTEST) else { return };
    let c = Core::new(&rom);
    let mut pcm = vec![0i16; 4096 * 2];
    let mut total = 0usize;
    for _ in 0..60 {
        c.frames(1);
        loop {
            let n = unsafe { fb_nes_audio_read(c.0, pcm.as_mut_ptr(), 4096) };
            total += n;
            if n == 0 {
                break;
            }
        }
    }
    let info = unsafe { fb_nes_info(c.0) };
    let secs = 60.0 * info.fps_den as f64 / info.fps_num as f64;
    let rate = total as f64 / secs;
    assert!((rate - 48_000.0).abs() <= 960.0, "{rate:.0} frames per emulated second");

    // Unread audio is capped at 200 ms.
    c.frames(60);
    let mut big = vec![0i16; 48_000 * 2];
    let kept = unsafe { fb_nes_audio_read(c.0, big.as_mut_ptr(), 48_000) };
    assert_eq!(kept, AUDIO_CAP);
}

#[test]
fn t4_state_round_trip() {
    let Some(rom) = load_rom(NESTEST) else { return };
    let c = Core::new(&rom);
    c.frames(60);
    // Press something so the 60 frames after the save are not idle.
    unsafe { fb_nes_set_input(c.0, 0, 1 << 7) };
    let state = c.save();
    c.frames(60);
    let want = c.hash();
    let st = unsafe { fb_nes_state_load(c.0, state.as_ptr(), state.len()) };
    assert_eq!(st, FbStatus::Ok);
    c.frames(60);
    assert_eq!(c.hash(), want);
}

#[test]
fn t5_sram() {
    let Some(rom) = load_rom(BATTERY) else { return };
    let c = Core::new(&rom);
    let size = unsafe { fb_nes_sram_size(c.0) };
    assert_eq!(size, 8192);
    let save: Vec<u8> = (0..size).map(|i| (i * 7 + 3) as u8).collect();
    unsafe {
        assert_eq!(fb_nes_sram_write(c.0, save.as_ptr(), size - 1), FbStatus::ErrSave, "wrong size");
        assert_eq!(fb_nes_sram_write(c.0, save.as_ptr(), size), FbStatus::Ok);
        assert!(!fb_nes_sram_dirty(c.0));
        let mut back = vec![0u8; size + 16];
        assert_eq!(fb_nes_sram_read(c.0, back.as_mut_ptr(), back.len()), size);
        assert_eq!(&back[..size], &save[..]);
        let mut small = [0u8; 16];
        assert_eq!(fb_nes_sram_read(c.0, small.as_mut_ptr(), 16), 16);
        assert_eq!(&small[..], &save[..16]);
    }
    // The dirty flag follows the CPU's writes to battery RAM and holds until the next read.
    c.frames(60);
    let dirty = unsafe { fb_nes_sram_dirty(c.0) };
    let mut back = vec![0u8; size];
    unsafe { fb_nes_sram_read(c.0, back.as_mut_ptr(), size) };
    assert_eq!(dirty, back != save, "dirty iff the RAM changed");
    assert!(!unsafe { fb_nes_sram_dirty(c.0) }, "a read clears the flag");

    // nestest has no battery.
    let Some(rom) = load_rom(NESTEST) else { return };
    let n = Core::new(&rom);
    let byte = [0u8; 1];
    unsafe {
        assert_eq!(fb_nes_sram_size(n.0), 0);
        assert_eq!(fb_nes_sram_write(n.0, byte.as_ptr(), 1), FbStatus::ErrSave);
        assert!(!fb_nes_sram_dirty(n.0));
    }
}

#[test]
fn t6_bad_rom_and_bad_state() {
    let mut garbage = vec![0u8; 40_000];
    let mut x = 0x1234_5678u32;
    for b in &mut garbage {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    let mut st = FbStatus::Ok;
    let p = unsafe { fb_nes_create(garbage.as_ptr(), garbage.len(), std::ptr::null(), 0, &mut st) };
    assert!(p.is_null());
    assert_eq!(st, FbStatus::ErrRom);
    // A header with nothing behind it.
    let header = *b"NES\x1a\x02\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    let p = unsafe { fb_nes_create(header.as_ptr(), header.len(), std::ptr::null(), 0, &mut st) };
    assert!(p.is_null());
    assert_eq!(st, FbStatus::ErrRom);

    let Some(rom) = load_rom(NESTEST) else { return };
    let c = Core::new(&rom);
    c.frames(10);
    let good = c.save();
    let load = |d: &[u8]| unsafe { fb_nes_state_load(c.0, d.as_ptr(), d.len()) };
    assert_eq!(load(&garbage), FbStatus::ErrState, "random bytes");
    // Something shaped like another core's state (a different magic).
    let mut other = good.clone();
    other[..4].copy_from_slice(b"SBGA");
    assert_eq!(load(&other), FbStatus::ErrState, "another core's magic");
    let mut corrupt = good.clone();
    corrupt.truncate(good.len() / 2);
    assert_eq!(load(&corrupt), FbStatus::ErrState, "truncated");
    // A state from a different game.
    if let Some(rom2) = load_rom(BATTERY) {
        let d = Core::new(&rom2);
        let theirs = d.save();
        assert_eq!(load(&theirs), FbStatus::ErrState, "another game");
    }
    // The core is still healthy after all of that.
    assert_eq!(load(&good), FbStatus::Ok);
    c.frames(1);
}

#[test]
fn cheats_and_zapper() {
    let Some(rom) = load_rom(NESTEST) else { return };
    let c = Core::new(&rom);
    let codes = CString::new("SXIOPO\n\n0300:12\nnot a code\n0301?00:34+SXIOPO\n").unwrap();
    let mut rejected = 99u32;
    assert_eq!(unsafe { fb_nes_set_cheats(c.0, codes.as_ptr(), &mut rejected) }, 3);
    assert_eq!(rejected, 1);
    let empty = CString::new("").unwrap();
    assert_eq!(unsafe { fb_nes_set_cheats(c.0, empty.as_ptr(), &mut rejected) }, 0);
    assert_eq!(rejected, 0);
    unsafe {
        fb_nes_set_zapper(c.0, true, 128, 120, true);
        c.frames(2);
        fb_nes_set_zapper(c.0, true, -1, -1, false);
        c.frames(2);
        fb_nes_set_zapper(c.0, false, 0, 0, false);
        fb_nes_set_input(c.0, 1, 0x3FF);
        fb_nes_set_input(c.0, 5, 0xFF);
    }
    c.frames(2);
}
