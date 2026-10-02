//! Battery save round trip on a real cartridge (skipped when the ROM is absent):
//! Zelda registers the name AAA, the battery RAM is taken with `save_data`, a fresh machine
//! loads it with `load_save`, and its file select must show the same registered file.

use nes_test::checks::run_and_check;
use nes_test::golden::Check;
use nes_test::input_script::InputScript;

#[test]
fn zelda_save_survives_power_cycle() {
    let root = nes_test::repo_root();
    let rom = root.join("Games/Legend of Zelda, The (USA) (Rev 1).zip");
    if !rom.exists() {
        eprintln!("SKIP: {} not present", rom.display());
        return;
    }
    let mut a = nes_test::build_nes(&rom, None).unwrap();
    let script = InputScript::load(&root.join("tests/inputs/zelda-register.toml")).unwrap();
    let out = run_and_check(&mut a, 2200, &script, Check::None, None).unwrap();
    assert!(a.save_dirty(), "registering a name writes battery RAM");
    let sav = a.save_data().expect("Zelda has battery RAM");

    let mut b = nes_test::build_nes(&rom, None).unwrap();
    b.load_save(&sav);
    let to_select = InputScript::from_steps(vec![
        nes_test::golden::InputStep { frame: 300, press: Some("START".into()), ..Default::default() },
        nes_test::golden::InputStep { frame: 305, release: Some("START".into()), ..Default::default() },
    ]);
    let back = run_and_check(&mut b, 420, &to_select, Check::None, None).unwrap();
    assert_eq!(back.hash, out.hash, "file select after power cycle shows the saved file");
}
