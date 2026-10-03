//! `tests/golden.toml` / `tests/compat.toml` schema.
//!
//! ```toml
//! [defaults]
//! hash = "xxh3-64"
//! frames = 600
//!
//! [[rom]]
//! path = "nes-test-roms/instr_test-v5/rom_singles/01-basics.nes"  # relative to NES_TESTS_DIR (or absolute)
//! check = "auto"            # auto | blargg | blargg-old | nestest | none (default auto)
//! frames = 900              # upper bound; blargg checks stop as soon as the ROM reports
//! golden = "3f2a9c1d7e5b8a04"  # optional frame hash after `frames`
//! input = [{ frame = 4, press = "A" }, { frame = 6, release = "A" }]
//! expect = "Passed"         # optional substring of the blargg text
//! submapper = 4            # optional: run as NES 2.0 with this submapper
//! region = "pal"           # optional: force ntsc | pal | dendy
//! skip = "reason"
//! note = "free text"
//! ```

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Defaults {
    #[serde(default = "default_hash")]
    pub hash: String,
    #[serde(default = "default_frames")]
    pub frames: u32,
}

fn default_hash() -> String {
    "xxh3-64".into()
}
fn default_frames() -> u32 {
    600
}

impl Default for Defaults {
    fn default() -> Self {
        Defaults { hash: default_hash(), frames: default_frames() }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Check {
    /// Blargg protocol if the ROM writes the $6001 signature, otherwise only the golden hash.
    #[default]
    Auto,
    Blargg,
    /// The 2005-era blargg tests: the result code at $F8 (1 = passed, >= 2 = failure code) after
    /// `frames`, since they predate the $6000 protocol.
    BlarggOld,
    Nestest,
    None,
}

impl std::str::FromStr for Check {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Ok(match s {
            "auto" => Check::Auto,
            "blargg" => Check::Blargg,
            "blargg-old" => Check::BlarggOld,
            "nestest" => Check::Nestest,
            "none" => Check::None,
            _ => return Err(format!("unknown check {s:?} (auto|blargg|blargg-old|nestest|none)")),
        })
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct InputStep {
    pub frame: u32,
    #[serde(default)]
    pub press: Option<String>,
    #[serde(default)]
    pub release: Option<String>,
    /// Port 1 or 2 (default 1).
    #[serde(default)]
    pub port: Option<u8>,
    /// Zapper on port 2: where it points from this frame on (x, y on the 256x240 picture; off
    /// the picture = at no light). `press`/`release` = "TRIGGER" pulls the trigger.
    #[serde(default)]
    pub aim: Option<[i32; 2]>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RomEntry {
    pub path: String,
    #[serde(default)]
    pub check: Check,
    #[serde(default)]
    pub golden: Option<String>,
    #[serde(default)]
    pub frames: Option<u32>,
    #[serde(default)]
    pub input: Vec<InputStep>,
    /// Input script file (relative to the repo root), merged with `input`.
    #[serde(default)]
    pub input_file: Option<String>,
    #[serde(default)]
    pub expect: Option<String>,
    #[serde(default)]
    pub audio_frames_min: Option<u32>,
    #[serde(default)]
    pub skip: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// Run the ROM as NES 2.0 with this submapper (the header is rewritten in memory), to test
    /// board revisions an iNES 1.0 test ROM cannot select (e.g. MMC3 rev A = 4).
    #[serde(default)]
    pub submapper: Option<u8>,
    /// Force the console region: "ntsc", "pal" or "dendy" (default: from the header).
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct GoldenFile {
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default, rename = "rom")]
    pub roms: Vec<RomEntry>,
}

impl GoldenFile {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&text)?)
    }

    pub fn frames_for(&self, e: &RomEntry) -> u32 {
        e.frames.unwrap_or(self.defaults.frames)
    }
}

/// Render a `[[rom]]` stanza for `--record`.
pub fn stanza(path: &str, check: Check, frames: u32, hash: u64) -> String {
    let check_s = match check {
        Check::Auto => String::new(),
        Check::Blargg => "check = \"blargg\"\n".into(),
        Check::BlarggOld => "check = \"blargg-old\"\n".into(),
        Check::Nestest => "check = \"nestest\"\n".into(),
        Check::None => "check = \"none\"\n".into(),
    };
    format!("[[rom]]\npath = \"{path}\"\n{check_s}frames = {frames}\ngolden = \"{hash:016x}\"\n")
}
