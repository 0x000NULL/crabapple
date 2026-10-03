//! Scripted input: `{frame, press|release, port}` steps applied before the given frame runs.
//! Files are TOML: `steps = [{ frame = 4, press = "A" }, { frame = 6, release = "A" }]`.
//! Several buttons may be combined with `+` ("A+START"). A press stays held until released.
//! `RESET` is a pseudo-button: pressing it presses the console's reset button once.
//! A step with `aim = [x, y]` plugs a Zapper into port 2 and points it there; `TRIGGER` is its
//! trigger, pressed and released like a button (`{ frame = 90, aim = [128, 100], press = "TRIGGER" }`).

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

    /// The Zapper while `frame` runs: `None` until a step aims it.
    pub fn zapper_at(&self, frame: u32) -> Option<nes_core::Zapper> {
        let mut z: Option<nes_core::Zapper> = None;
        let has = |k: &Option<String>| k.as_deref().is_some_and(|p| p.split('+').any(|b| b.trim().eq_ignore_ascii_case("TRIGGER")));
        for s in self.steps.iter().take_while(|s| s.frame <= frame) {
            if let Some([x, y]) = s.aim {
                let t = z.map_or(false, |z| z.trigger);
                z = Some(nes_core::Zapper { x, y, trigger: t });
            }
            if let Some(zz) = z.as_mut() {
                if has(&s.press) {
                    zz.trigger = true;
                }
                if has(&s.release) {
                    zz.trigger = false;
                }
            }
        }
        z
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
        if name.is_empty() || name.eq_ignore_ascii_case("RESET") || name.eq_ignore_ascii_case("TRIGGER") {
            continue;
        }
        m |= Buttons::from_name(name).ok_or_else(|| anyhow!("unknown button {name:?}"))?;
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zapper_steps_aim_and_pull_the_trigger() {
        let s: ScriptFile = toml::from_str(
            r#"steps = [
                { frame = 10, aim = [120, 80] },
                { frame = 12, press = "TRIGGER" },
                { frame = 14, release = "TRIGGER", aim = [-1, -1] },
                { frame = 14, press = "A" },
            ]"#,
        )
        .unwrap();
        let s = InputScript::from_steps(s.steps);
        assert_eq!(s.zapper_at(9), None, "no Zapper until a step aims it");
        let z = |x, y, trigger| Some(nes_core::Zapper { x, y, trigger });
        assert_eq!(s.zapper_at(10), z(120, 80, false));
        assert_eq!(s.zapper_at(13), z(120, 80, true));
        assert_eq!(s.zapper_at(14), z(-1, -1, false));
        assert_eq!(s.buttons_at(14).unwrap()[0].0, 1, "TRIGGER is not a pad button; A still is");
    }
}
