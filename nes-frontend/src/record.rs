//! `--record-input FILE`: the buttons of a play session written as an input script
//! (`nes-test --input`, `tests/inputs/*.toml`), so a stretch played by hand replays headless and
//! can be pinned in `tests/compat.toml`.
//!
//! Each change of a port's buttons becomes a press or release step before the frame it applies
//! to, counted from power-on like the harness does; the console's reset button is a `RESET`
//! press. A replay matches the session only while nothing breaks the chain of frames: loading a
//! save state, rewinding or a battery save from an earlier run (the harness starts with blank
//! RAM) all do, and the file says so in a comment.

use nes_core::Buttons;
use std::path::PathBuf;

pub struct Recorder {
    path: PathBuf,
    held: [u8; 2],
    steps: Vec<String>,
    notes: Vec<String>,
}

fn names(mask: u8) -> String {
    (0..8).filter(|i| mask & (1 << i) != 0).map(|i| Buttons::NAMES[i]).collect::<Vec<_>>().join("+")
}

impl Recorder {
    pub fn new(path: PathBuf) -> Self {
        Recorder { path, held: [0; 2], steps: Vec::new(), notes: Vec::new() }
    }

    fn step(&mut self, frame: u64, kind: &str, mask: u8, port: usize) {
        let port = if port == 0 { String::new() } else { format!(", port = {}", port + 1) };
        self.steps.push(format!("  {{ frame = {frame}, {kind} = \"{}\"{port} }},", names(mask)));
    }

    /// The buttons that will be held while frame `frame` (from power-on) runs.
    pub fn frame(&mut self, frame: u64, masks: [u8; 2]) {
        for p in 0..2 {
            let (now, was) = (masks[p], self.held[p]);
            if was & !now != 0 {
                self.step(frame, "release", was & !now, p);
            }
            if now & !was != 0 {
                self.step(frame, "press", now & !was, p);
            }
            self.held[p] = now;
        }
    }

    /// The reset button, pressed before frame `frame`.
    pub fn reset(&mut self, frame: u64) {
        self.steps.push(format!("  {{ frame = {frame}, press = \"RESET\" }},"));
    }

    /// Something made the session diverge from a plain replay (a state load, rewinding).
    pub fn diverged(&mut self, frame: u64, why: &str) {
        if self.notes.len() < 8 {
            eprintln!("record-input: {why} at frame {frame}; the replay will differ from here");
            self.notes.push(format!("# frame {frame}: {why}, so the replay differs from the session after it"));
        }
    }

    pub fn text(&self) -> String {
        let mut out = String::from("# Recorded by crabapple --record-input; replay with nes-test --input.\n");
        for n in &self.notes {
            out.push_str(n);
            out.push('\n');
        }
        out.push_str("steps = [\n");
        for s in &self.steps {
            out.push_str(s);
            out.push('\n');
        }
        out.push_str("]\n");
        out
    }

    pub fn save(&self) {
        match std::fs::write(&self.path, self.text()) {
            Ok(()) => println!("input recorded: {} ({} steps)", self.path.display(), self.steps.len()),
            Err(e) => eprintln!("record-input: writing {}: {e}", self.path.display()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nes_test::input_script::InputScript;

    #[test]
    fn a_recording_replays_as_the_same_buttons() {
        let dir = std::env::temp_dir().join(format!("crabapple-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rec.toml");
        let frames: Vec<[u8; 2]> = vec![[0, 0], [0x08, 0], [0x08, 0], [0x81, 0x02], [0x80, 0x02], [0, 0], [0x01, 0]];
        {
            let mut r = Recorder::new(path.clone());
            for (f, m) in frames.iter().enumerate() {
                r.frame(f as u64, *m);
            }
            r.reset(7);
        }
        let script = InputScript::load(&path).unwrap();
        for (f, m) in frames.iter().enumerate() {
            let b = script.buttons_at(f as u32).unwrap();
            assert_eq!([b[0].0, b[1].0], *m, "frame {f}");
        }
        assert!(script.reset_at(7));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
