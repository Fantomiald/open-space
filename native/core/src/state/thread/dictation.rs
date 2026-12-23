//! `src/state/dictation.ts`: the timing of a dictation, the bars of its wave, and the words put in the message box.

use std::borrow::Borrow;

use crate::rules::js;

pub const HOLD_MS: f64 = 400.0;
pub const MAX_DICTATION_MS: f64 = 5.0 * 60_000.0;
pub const WAVE_STEP_MS: f64 = 70.0;

pub fn loudness(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&sample| f64::from(sample) * f64::from(sample)).sum();
    (sum / samples.len() as f64).sqrt()
}

/// From 0 for silence to 1 for a shout.
pub fn wave_height(rms: f64) -> f64 {
    if rms <= 0.005 {
        return 0.0;
    }
    ((rms / 0.005).log2() / (0.4_f64 / 0.005).log2()).min(1.0)
}

/// Adds a sample to the wave, which keeps the last `size`, the newest at the end.
pub fn push_sample(history: &mut Vec<f64>, value: f64, size: usize) {
    history.push(value);
    history.drain(..history.len().saturating_sub(size));
}

/// What is typed followed by what was dictated, with one space between.
pub fn with_dictated(current: &str, dictated: &str) -> String {
    let text = js::trim(dictated);
    let apart = !text.is_empty() && !current.is_empty() && !current.ends_with(js::is_space);
    format!("{current}{}{text}", if apart { " " } else { "" })
}

/// "1:15"
pub fn elapsed_label(ms: f64) -> String {
    let seconds = (ms / 1000.0).floor().max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn install_command<S: Borrow<str>>(missing: &[S]) -> String {
    format!("brew install {}", missing.join(" "))
}

#[cfg(test)]
mod tests {
    use super::{elapsed_label, install_command, loudness, push_sample, wave_height, with_dictated};

    /// puts the dictated words after what is typed, with one space between
    #[test]
    fn dictated_words_follow_what_is_typed() {
        assert_eq!(with_dictated("", " bonjour "), "bonjour");
        assert_eq!(with_dictated("regarde", "le test"), "regarde le test");
        assert_eq!(with_dictated("regarde\n", "le test"), "regarde\nle test");
        assert_eq!(with_dictated("regarde", "  "), "regarde");
    }

    /// turns the loudness into a bar height from 0 to 1, silence flat and a shout at the top
    #[test]
    fn loudness_makes_a_bar_from_silence_to_a_shout() {
        assert_eq!(loudness(&[]), 0.0);
        assert_eq!(loudness(&[0.5, -0.5]), 0.5);
        assert_eq!(wave_height(0.0), 0.0);
        assert_eq!(wave_height(0.004), 0.0);
        assert!(wave_height(0.01) > 0.0);
        assert_eq!(wave_height(0.9), 1.0);
        let heights = [0.01, 0.03, 0.08, 0.2, 0.5].map(wave_height);
        assert!(heights.windows(2).all(|pair| pair[0] <= pair[1]), "{heights:?}");
    }

    /// keeps the last samples of the wave, the newest at the end
    #[test]
    fn the_wave_keeps_its_last_samples() {
        let pushed = |history: &[f64], value, size| {
            let mut history = history.to_vec();
            push_sample(&mut history, value, size);
            history
        };
        assert_eq!(pushed(&[], 0.5, 3), [0.5]);
        assert_eq!(pushed(&[0.1, 0.2, 0.3], 0.4, 3), [0.2, 0.3, 0.4]);
        assert_eq!(pushed(&[0.1, 0.2, 0.3, 0.4], 0.5, 2), [0.4, 0.5]);
    }

    /// gives one install command for the missing tools
    #[test]
    fn one_command_installs_the_missing_tools() {
        assert_eq!(install_command(&["whisper-cpp"]), "brew install whisper-cpp");
        assert_eq!(install_command(&["ffmpeg", "whisper-cpp"]), "brew install ffmpeg whisper-cpp");
    }

    /// writes the time spent as minutes and seconds
    #[test]
    fn the_time_spent_is_minutes_and_seconds() {
        assert_eq!(elapsed_label(0.0), "0:00");
        assert_eq!(elapsed_label(9_400.0), "0:09");
        assert_eq!(elapsed_label(75_000.0), "1:15");
        assert_eq!(elapsed_label(-5.0), "0:00");
    }
}
