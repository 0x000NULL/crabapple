//! `cargo test` driver: runs every `[[rom]]` in `tests/golden.toml` and `tests/compat.toml`.
//!
//! golden.toml skips (and says so) when `NES_TESTS_DIR` is unset, unless `NES_TESTS_REQUIRED=1`.
//! compat.toml entries skip when the ROM is absent or the golden is not pinned yet.

use nes_test::checks::run_entry;
use nes_test::golden::GoldenFile;

#[test]
fn golden_roms() {
    let path = nes_test::repo_root().join("tests").join("golden.toml");
    let file = GoldenFile::load(&path).expect("tests/golden.toml parses");
    if nes_test::tests_dir().is_none() {
        let msg = "skipped: NES_TESTS_DIR not set (run scripts/fetch-tests.ps1)";
        if std::env::var("NES_TESTS_REQUIRED").map_or(false, |v| v == "1") {
            panic!("{msg}");
        }
        eprintln!("{msg}");
        return;
    }
    let mut failures = Vec::new();
    let mut ran = 0;
    for e in &file.roms {
        if let Some(reason) = &e.skip {
            eprintln!("SKIP {} ({reason})", e.path);
            continue;
        }
        ran += 1;
        match run_entry(&file, e) {
            Ok(out) => {
                let status = if out.passed() { "PASS" } else { "FAIL" };
                eprintln!("{status} {} frames={} hash={:016x} check={:?} golden_ok={:?}", e.path, out.frames, out.hash, out.check, out.golden_ok);
                if !out.passed() {
                    failures.push(format!("{}: {:?} golden_ok={:?} hash={:016x}\n  {}", e.path, out.check, out.golden_ok, out.hash, out.cpu_state));
                }
            }
            Err(err) => failures.push(format!("{}: error {err:#}", e.path)),
        }
    }
    assert!(failures.is_empty(), "{} of {ran} ROM entries failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn compat_roms() {
    let path = nes_test::repo_root().join("tests").join("compat.toml");
    let file = GoldenFile::load(&path).expect("tests/compat.toml parses");
    let mut failures = Vec::new();
    for e in &file.roms {
        let rom = nes_test::repo_root().join(&e.path);
        if !rom.exists() {
            eprintln!("SKIP {} (ROM not present)", e.path);
            continue;
        }
        if e.golden.is_none() {
            eprintln!("SKIP {} (golden not pinned yet)", e.path);
            continue;
        }
        match run_entry(&file, e) {
            Ok(out) => {
                let status = if out.passed() { "PASS" } else { "FAIL" };
                eprintln!("{status} {} frames={} hash={:016x} golden_ok={:?}", e.path, out.frames, out.hash, out.golden_ok);
                if !out.passed() {
                    failures.push(format!("{}: hash={:016x} golden_ok={:?} audio_frames={} audio_ok={:?}", e.path, out.hash, out.golden_ok, out.audio_frames, out.audio_ok));
                }
            }
            Err(err) => failures.push(format!("{}: error {err:#}", e.path)),
        }
    }
    assert!(failures.is_empty(), "compat failures:\n{}", failures.join("\n"));
}
