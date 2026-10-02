//! AccuracyCoin (100thCoin): 144 tests on one NROM cartridge. Pressing Start on the page index
//! runs them all (`tests/inputs/accuracycoin-all.toml`). Each test's result byte lives in
//! $0400-$04FF: low bits 1 = pass, 2 = fail with the error code in the upper six bits.
//!
//! Test names and result addresses come from AccuracyCoin.asm (`table "Name", $FF, result_X, ...`
//! and `result_X = $04nn`). `tests/accuracycoin.toml` lists the known failures with their causes
//! (mirrored in docs/COMPAT.md). This test fails on any failure not in that list, which is a
//! regression. It also fails on a listed test that now passes, so the list stays honest.

use nes_test::checks::run_and_check;
use nes_test::golden::Check;
use nes_test::input_script::InputScript;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Known {
    #[serde(default)]
    draw: Vec<String>,
    #[serde(default)]
    fail: Vec<KnownFail>,
}

#[derive(Deserialize)]
struct KnownFail {
    name: String,
    #[allow(dead_code)]
    code: u8,
    #[allow(dead_code)]
    cause: String,
}

/// (name, result address) pairs in ROM order.
fn tests_from_asm(asm: &str) -> Vec<(String, u16)> {
    let mut addr = BTreeMap::new();
    for line in asm.lines() {
        let l = line.trim_start();
        if let Some(rest) = l.strip_prefix("result_") {
            if let Some((name, val)) = rest.split_once('=') {
                if let Some(hex) = val.trim().strip_prefix('$') {
                    let hex: String = hex.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
                    if let Ok(a) = u16::from_str_radix(&hex, 16) {
                        addr.insert(format!("result_{}", name.trim()), a);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for line in asm.lines() {
        let l = line.trim_start();
        let Some(rest) = l.strip_prefix("table") else { continue };
        let Some(q1) = rest.find('"') else { continue };
        let Some(q2) = rest[q1 + 1..].find('"') else { continue };
        let name = rest[q1 + 1..q1 + 1 + q2].trim().to_string();
        let tail = &rest[q1 + 2 + q2..];
        let Some(r) = tail.split(',').map(str::trim).find(|t| t.starts_with("result_")) else { continue };
        if r == "result_Unimplemented" {
            continue;
        }
        if let Some(&a) = addr.get(r) {
            out.push((name, a));
        }
    }
    out
}

#[test]
fn accuracycoin() {
    let Some(dir) = nes_test::tests_dir() else {
        eprintln!("skipped: NES_TESTS_DIR not set");
        return;
    };
    let base = dir.join("AccuracyCoin");
    let asm = std::fs::read(base.join("AccuracyCoin.asm")).expect("AccuracyCoin.asm");
    let asm = String::from_utf8_lossy(&asm);
    let tests = tests_from_asm(&asm);
    assert!(tests.len() > 100, "parsed only {} tests from the asm", tests.len());

    let root = nes_test::repo_root();
    let known: Known = toml::from_str(&std::fs::read_to_string(root.join("tests/accuracycoin.toml")).unwrap()).unwrap();
    let script = InputScript::load(&root.join("tests/inputs/accuracycoin-all.toml")).unwrap();
    let mut nes = nes_test::build_nes(&base.join("AccuracyCoin.nes"), None).unwrap();
    run_and_check(&mut nes, 4000, &script, Check::None, None).unwrap();

    let mut passed = 0;
    let mut new_fails = Vec::new();
    let mut fixed = Vec::new();
    let mut counted = 0;
    for (name, a) in &tests {
        if known.draw.contains(name) {
            continue;
        }
        counted += 1;
        let v = nes.peek(*a);
        let listed = known.fail.iter().any(|k| &k.name == name);
        if v & 3 == 1 {
            passed += 1;
            if listed {
                fixed.push(name.clone());
            }
        } else if !listed {
            let what = if v & 3 == 2 { format!("error code {}", v >> 2) } else { format!("not run (byte ${v:02X})") };
            new_fails.push(format!("{name}: {what}"));
        }
    }
    eprintln!("AccuracyCoin: {passed} / {counted} passed");
    assert!(new_fails.is_empty(), "AccuracyCoin regressions:\n{}", new_fails.join("\n"));
    assert!(fixed.is_empty(), "now passing, remove from tests/accuracycoin.toml:\n{}", fixed.join("\n"));
}
