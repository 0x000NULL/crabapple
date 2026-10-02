//! Savestate round trip: run N frames, save, run M frames (hash A), load, run M frames again
//! (hash B), and require A == B on frame and audio. Covers NROM, MMC1 and MMC3 test ROMs.
//! Also checks that garbage, a wrong version and a wrong game are refused.

use nes_core::StateError;

fn digest(nes: &mut nes_core::Nes, frames: u32) -> (u64, u64) {
    let mut audio = Vec::new();
    for _ in 0..frames {
        nes.run_frame();
        nes.drain_audio(&mut audio);
    }
    let mut bytes = Vec::with_capacity(audio.len() * 4);
    for s in &audio {
        bytes.extend_from_slice(&s[0].to_le_bytes());
        bytes.extend_from_slice(&s[1].to_le_bytes());
    }
    (nes_test::fb_hash(nes.framebuffer()), xxhash_rust::xxh3::xxh3_64(&bytes))
}

#[test]
fn round_trip_resumes_identically() {
    let Some(dir) = nes_test::tests_dir() else {
        eprintln!("skipped: NES_TESTS_DIR not set");
        return;
    };
    for rom in [
        "nes-test-roms/ppu_vbl_nmi/ppu_vbl_nmi.nes",
        "nes-test-roms/instr_test-v5/all_instrs.nes",
        "nes-test-roms/mmc3_test_2/rom_singles/4-scanline_timing.nes",
        "nes-test-roms/apu_test/apu_test.nes",
    ] {
        let mut nes = nes_test::build_nes(&dir.join(rom), None).unwrap();
        digest(&mut nes, 37);
        let state = nes.save_state();
        let a = digest(&mut nes, 90);
        nes.load_state(&state).unwrap();
        let b = digest(&mut nes, 90);
        assert_eq!(a, b, "{rom}: resumed run differs");
    }
}

#[test]
fn refuses_bad_states() {
    let Some(dir) = nes_test::tests_dir() else {
        return;
    };
    let mut a = nes_test::build_nes(&dir.join("nes-test-roms/ppu_vbl_nmi/ppu_vbl_nmi.nes"), None).unwrap();
    let mut b = nes_test::build_nes(&dir.join("nes-test-roms/instr_test-v5/all_instrs.nes"), None).unwrap();
    let mut st = a.save_state();
    assert_eq!(a.load_state(b"garbage"), Err(StateError::BadMagic));
    assert_eq!(b.load_state(&st), Err(StateError::WrongGame));
    st[4] = 0xEE;
    assert!(matches!(a.load_state(&st), Err(StateError::Version(_))));
}
