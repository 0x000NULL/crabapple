//! blargg apu_mixer: each ROM beeps, plays the channel under test against the inverse waveform
//! on the DMC DAC, then beeps again. With correct relative volumes and non-linear mixing, the
//! stretch between the beeps cancels to near silence. Its $6000 status is 0 regardless, so the
//! check is on the audio: the loudest 200 ms window between the beeps must stay under 5% (-26 dB) of the
//! beep level. The noise ROM is designed to fade in and out audibly, so it isn't checked this way.

use nes_test::checks::run_and_check_capture;
use nes_test::golden::Check;
use nes_test::input_script::InputScript;

fn windows(samples: &[[i16; 2]], win: usize) -> Vec<f64> {
    samples
        .chunks(win)
        .filter(|c| c.len() == win)
        .map(|c| (c.iter().map(|s| (s[0] as f64).powi(2)).sum::<f64>() / win as f64).sqrt())
        .collect()
}

#[test]
fn apu_mixer_cancels() {
    let Some(dir) = nes_test::tests_dir() else {
        eprintln!("skipped: NES_TESTS_DIR not set");
        return;
    };
    let mut failures = Vec::new();
    for name in ["dmc", "square", "triangle"] {
        let path = dir.join("nes-test-roms/apu_mixer").join(format!("{name}.nes"));
        let mut nes = nes_test::build_nes(&path, None).unwrap();
        let mut pcm = Vec::new();
        run_and_check_capture(&mut nes, 1800, &InputScript::default(), Check::None, None, Some(&mut pcm)).unwrap();
        let rms = windows(&pcm, nes.audio_rate() as usize / 5);
        let loud: Vec<usize> = rms.iter().enumerate().filter(|&(_, &r)| r > 1000.0).map(|(i, _)| i).collect();
        // Two beeps: the first loud run and the next loud run after a gap.
        let Some(&first) = loud.first() else {
            failures.push(format!("{name}: no beep found"));
            continue;
        };
        let end1 = loud.iter().copied().take_while(|&i| i < first + 4).max().unwrap();
        let Some(&start2) = loud.iter().find(|&&i| i > end1 + 1) else {
            failures.push(format!("{name}: no second beep"));
            continue;
        };
        let beep = rms[first..=end1].iter().cloned().fold(0.0, f64::max);
        let between = rms[end1 + 2..start2 - 1].iter().cloned().fold(0.0, f64::max);
        let ratio = between / beep;
        eprintln!("{name}: beep {beep:.0} rms, residue {between:.0} rms ({:.1}%)", ratio * 100.0);
        if ratio > 0.05 {
            failures.push(format!("{name}: residue {:.1}% of beep level", ratio * 100.0));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
