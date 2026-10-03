//! The bundled cheat database: libretro-database's NES cheats (CC-BY-SA 4.0, see
//! `CHEATS-LICENSE.txt`), built by `scripts/build-cheatdb.py` into
//! `assets/cheats-nes.txt.gz` and compiled into the player. It is unpacked the first time a game
//! looks itself up (about 1.5 MB of text).
//!
//! A game is found by the CRC32 of its PRG+CHR (Crabapple's game code, which is No-Intro's
//! headerless CRC), else by its file name with libretro's file-safe characters.

use std::path::Path;
use std::sync::OnceLock;

static PACKED: &[u8] = include_bytes!("../assets/cheats-nes.txt.gz");

/// One cheat from the database: a description and its code(s), `+`-chained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DbCheat {
    pub name: String,
    pub code: String,
}

fn text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        use std::io::Read;
        let mut s = String::new();
        if let Err(e) = flate2::read::GzDecoder::new(PACKED).read_to_string(&mut s) {
            eprintln!("cheat database: {e}");
            s.clear();
        }
        s
    })
}

/// The characters libretro replaces with `_` in its file names.
fn file_safe(name: &str) -> String {
    name.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect()
}

/// The database's cheats for a game: by `crc` (PRG+CHR), else by the ROM's file name.
pub fn lookup(crc: u32, rom: &Path) -> Vec<DbCheat> {
    let crc = format!("{crc:08X}");
    let stem = rom.file_stem().map(|s| file_safe(&s.to_string_lossy())).unwrap_or_default();
    let text = text();
    let mut by_name = None;
    let mut at = None;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        if let Some(head) = line.strip_prefix('@') {
            let (name, crcs) = head.trim_end().split_once('\t').unwrap_or((head.trim_end(), ""));
            let body = pos + line.len();
            if crcs.split(',').any(|c| c == crc) {
                at = Some(body);
                break;
            }
            if by_name.is_none() && name == stem {
                by_name = Some(body);
            }
        }
        pos += line.len();
    }
    let Some(start) = at.or(by_name) else { return Vec::new() };
    text[start..]
        .lines()
        .take_while(|l| !l.starts_with('@'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(name, code)| DbCheat { name: name.to_string(), code: code.to_string() })
        .collect()
}

/// Where the database came from (the header's `#source` line).
#[cfg(test)]
pub fn source() -> &'static str {
    text().lines().find_map(|l| l.strip_prefix("#source ")).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_games_by_crc_then_by_name() {
        assert!(source().starts_with("https://github.com/libretro/libretro-database "));
        // Super Mario Bros. (World): headerless CRC D445F698
        let smb = lookup(0xD445F698, Path::new("renamed.nes"));
        assert!(smb.len() > 100, "{}", smb.len());
        assert!(smb.iter().any(|c| c.code == "SXIOPO"), "the infinite-lives code");
        assert_eq!(lookup(0x0123_4567, Path::new("Super Mario Bros. (World).zip")), smb, "by name");
        assert!(lookup(0x0123_4567, Path::new("Not A Game (USA).nes")).is_empty());
        // every code in the bundle parses
        let mut n = 0;
        for l in text().lines().filter(|l| !l.starts_with('@') && !l.starts_with('#')) {
            let (_, code) = l.split_once('\t').expect("description TAB code");
            assert!(nes_core::Cheat::parse_list(code).is_ok(), "{l}");
            n += 1;
        }
        assert!(n > 30_000, "{n}");
    }

    #[test]
    fn file_safe_names_match_libretro() {
        assert_eq!(file_safe("Adam & Eve (Asia)"), "Adam _ Eve (Asia)");
    }
}
