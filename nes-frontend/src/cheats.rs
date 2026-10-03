//! A game's Game Genie codes: `<rom stem>.cheats.toml` beside the ROM (with the `.sav` and the
//! save states), edited from the pause menu's CHEATS page or by hand.
//!
//! ```toml
//! [[code]]
//! code = "SXIOPO"
//! name = "Infinite lives"
//! on = true
//! ```
//!
//! A code that does not parse is kept (and shown as BAD CODE) but never applied.

use anyhow::{Context, Result};
use nes_core::Cheat;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheatEntry {
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default = "yes")]
    pub on: bool,
}

fn yes() -> bool {
    true
}

impl CheatEntry {
    /// The codes (several when chained with `+`); `None` when any part does not parse.
    pub fn parsed(&self) -> Option<Vec<Cheat>> {
        Cheat::parse_list(&self.code).ok()
    }

    /// What the menu shows: the name, or the code when there is none.
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() { &self.code } else { &self.name }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    code: Vec<CheatEntry>,
}

#[derive(Clone, Debug, Default)]
pub struct CheatList {
    path: PathBuf,
    pub entries: Vec<CheatEntry>,
}

/// `<rom stem>.cheats.toml` beside the ROM.
pub fn cheats_path(rom: &Path) -> PathBuf {
    let stem = rom.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "game".into());
    rom.with_file_name(format!("{stem}.cheats.toml"))
}

impl CheatList {
    /// The game's codes; none when the file is missing. A file that is not valid TOML is
    /// reported and treated as empty (and left alone until the list is changed).
    pub fn load(rom: &Path) -> CheatList {
        let path = cheats_path(rom);
        let entries = match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<File>(&text) {
                Ok(f) => f.code,
                Err(e) => {
                    eprintln!("warning: {}: {e}", path.display());
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        CheatList { path, entries }
    }

    /// The codes to plug in: switched on and valid.
    pub fn active(&self) -> Vec<Cheat> {
        self.entries.iter().filter(|e| e.on).filter_map(|e| e.parsed()).flatten().collect()
    }

    pub fn save(&self) -> Result<()> {
        if self.entries.is_empty() && !self.path.exists() {
            return Ok(());
        }
        let text = toml::to_string(&File { code: self.entries.clone() })?;
        let text = format!("# Game Genie codes for this game. Edited by the pause menu's CHEATS page.\n\n{text}");
        std::fs::write(&self.path, text).with_context(|| format!("writing {}", self.path.display()))
    }

    pub fn toggle(&mut self, i: usize) {
        if let Some(e) = self.entries.get_mut(i) {
            e.on = !e.on;
        }
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.entries.len() {
            self.entries.remove(i);
        }
    }

    /// Add a code, switched on; the caller has checked that it parses.
    pub fn add(&mut self, code: &str, name: &str) {
        self.entries.push(CheatEntry { code: code.trim().to_ascii_uppercase(), name: name.trim().to_string(), on: true });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_keeps_bad_codes() {
        let dir = std::env::temp_dir().join(format!("crabapple-cheats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Super Mario Bros. (World).zip");
        let mut l = CheatList::load(&rom);
        assert!(l.entries.is_empty());
        l.save().unwrap();
        assert!(!cheats_path(&rom).exists(), "no file for no codes");
        l.add("sxiopo", "Infinite lives");
        l.add("91D9:AD", "");
        l.save().unwrap();
        assert_eq!(cheats_path(&rom), dir.join("Super Mario Bros. (World).cheats.toml"));
        std::fs::write(
            cheats_path(&rom),
            std::fs::read_to_string(cheats_path(&rom)).unwrap() + "\n[[code]]\ncode = \"NOPE\"\n",
        )
        .unwrap();
        let mut back = CheatList::load(&rom);
        assert_eq!(back.entries.len(), 3);
        assert_eq!((back.entries[0].code.as_str(), back.entries[0].label()), ("SXIOPO", "Infinite lives"));
        assert_eq!(back.entries[1].label(), "91D9:AD", "unnamed codes show the code");
        assert!(back.entries[2].on && back.entries[2].parsed().is_none(), "a bad code is kept, on by default");
        assert_eq!(back.active().len(), 2, "but never applied");
        back.toggle(0);
        assert_eq!(back.active(), vec![Cheat::parse("91D9:AD").unwrap()]);
        back.remove(2);
        back.save().unwrap();
        assert_eq!(CheatList::load(&rom).entries.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
