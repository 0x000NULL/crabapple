//! Scripted input: `{frame, press|release, port}` steps applied before the given frame runs.
//! Files are TOML: `steps = [{ frame = 4, press = "A" }, { frame = 6, release = "A" }]`.
//! Several buttons may be combined with `+` ("A+START"). A press stays held until released.
//! `RESET` is a pseudo-button: pressing it presses the console's reset button once.

use crate::golden::InputStep;
use anyhow::{anyhow, Result};
use nes_core::Buttons;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Default, Deserialize)]
struct ScriptFile {
    #[serde(default)]
    steps: Vec<InputStep>,
}

#[derive(Debug, Clone, Default)]
pub struct InputScript {
    steps: Vec<InputStep>,
}

impl InputScript {
    pub fn from_steps(mut steps: Vec<InputStep>) -> Self {
        steps.sort_by_key(|s| s.frame);
        InputScript { steps }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let f: ScriptFile = toml::from_str(&text)?;
        Ok(Self::from_steps(f.steps))
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn into_steps(self) -> Vec<InputStep> {
        self.steps
    }

    pub fn last_frame(&self) -> u32 {
        self.steps.last().map(|s| s.frame).unwrap_or(0)
    }

    /// Buttons held on both ports while `frame` runs.
    pub fn buttons_at(&self, frame: u32) -> Result<[Buttons; 2]> {
        let mut m = [0u8; 2];
        for s in self.steps.iter().take_while(|s| s.frame <= frame) {
            let p = (s.port.unwrap_or(1).clamp(1, 2) - 1) as usize;
            if let Some(k) = &s.press {
                m[p] |= parse_buttons(k)?;
            }
            if let Some(k) = &s.release {
                m[p] &= !parse_buttons(k)?;
            }
        }
        Ok([Buttons(m[0]), Buttons(m[1])])
    }

    /// The script presses RESET exactly at `frame`.
    pub fn reset_at(&self, frame: u32) -> bool {
        self.steps.iter().any(|s| s.frame == frame && s.press.as_deref().map_or(false, |p| p.split('+').any(|k| k.trim().eq_ignore_ascii_case("RESET"))))
    }
}

pub fn parse_buttons(s: &str) -> Result<u8> {
    let mut m = 0;
    for name in s.split('+') {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("RESET") {
            continue;
        }
        m |= Buttons::from_name(name).ok_or_else(|| anyhow!("unknown button {name:?}"))?;
    }
    Ok(m)
}
