//! Game Genie codes on a running machine: a synthetic cartridge that copies ROM bytes to RAM,
//! and Super Mario Bros.'s infinite-lives code checked against the real cartridge (skipped
//! when the ROM is absent).

use nes_core::{Cheat, Nes};

/// NROM: LDA $9000; STA $00; LDA $9001; STA $01; JMP to the start. $9000 = $11, $9001 = $22.
fn copier() -> Vec<u8> {
    let mut rom = vec![0u8; 16 + 0x8000 + 0x2000];
    rom[0..4].copy_from_slice(b"NES\x1A");
    rom[4] = 2;
    rom[5] = 1;
    let prg = &mut rom[16..16 + 0x8000];
    let code = [0xAD, 0x00, 0x90, 0x85, 0x00, 0xAD, 0x01, 0x90, 0x85, 0x01, 0x4C, 0x00, 0x80];
    prg[..code.len()].copy_from_slice(&code);
    prg[0x1000] = 0x11;
    prg[0x1001] = 0x22;
    for v in [0x7FFA, 0x7FFC, 0x7FFE] {
        prg[v] = 0x00;
        prg[v + 1] = 0x80;
    }
    rom
}

fn ram(nes: &Nes) -> (u8, u8) {
    (nes.peek(0x0000), nes.peek(0x0001))
}

#[test]
fn codes_patch_cartridge_reads() {
    let mut nes = Nes::new(&copier(), Default::default()).unwrap();
    nes.run_frame();
    assert_eq!(ram(&nes), (0x11, 0x22), "no codes");
    nes.set_cheats(&[Cheat::parse("9000:5A").unwrap(), Cheat::parse("9001?99:77").unwrap()]);
    nes.run_frame();
    assert_eq!(ram(&nes), (0x5A, 0x22), "the compare code waits for its byte");
    nes.set_cheats(&[Cheat::parse("9001?22:77").unwrap()]);
    nes.run_frame();
    assert_eq!(ram(&nes), (0x11, 0x77));
    assert_eq!(nes.peek(0x9001), 0x22, "peek shows the cartridge, not the code");
    let saved = nes.save_state();
    nes.reset();
    nes.load_state(&saved).unwrap();
    nes.run_frame();
    assert_eq!(ram(&nes), (0x11, 0x77), "codes outlive resets and state loads");
    nes.set_cheats(&[]);
    nes.run_frame();
    assert_eq!(ram(&nes), (0x11, 0x22), "unplugged");
    // a held RAM byte: the program's own store lands, but reads see the cheat
    nes.set_cheats(&Cheat::parse_list("0000:99+0801:42").unwrap());
    nes.run_frame();
    use nes_core::cpu::CpuBus;
    assert_eq!((nes.bus.read(0x0000), nes.bus.read(0x0001), nes.bus.read(0x1001)), (0x99, 0x42, 0x42), "$0801 and $1001 mirror $0001");
    assert_eq!(ram(&nes), (0x11, 0x22), "memory underneath is the program's (peek shows it)");
}

#[test]
fn smb_infinite_lives_patches_the_decrement() {
    let rom = nes_test::repo_root().join("Games/Super Mario Bros. (World).zip");
    if !rom.exists() {
        eprintln!("SKIP: {} not present", rom.display());
        return;
    }
    let nes = nes_test::build_nes(&rom, None).unwrap();
    let c = Cheat::parse("SXIOPO").unwrap();
    // DEC $075A (lives) at $91D9; the code turns the opcode into LDA abs
    assert_eq!((nes.peek(c.addr), nes.peek(c.addr + 1), nes.peek(c.addr + 2)), (0xCE, 0x5A, 0x07));
    assert_eq!(c.value, 0xAD);
}
