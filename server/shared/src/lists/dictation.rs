//! The rate of a recording sent to be transcribed by the dictation's model (shared/dictation.ts).

/// The rate a `Content-Type` gives, for raw speech (`audio/l16;rate=16000`); None for anything else.
pub fn speech_rate(content_type: Option<&str>) -> Option<u32> {
    let rate = content_type?.strip_prefix("audio/l16;rate=")?;
    if !(4..=6).contains(&rate.len()) || !rate.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    rate.parse().ok().filter(|rate| (8000..=192_000).contains(rate))
}

pub fn speech_type(rate: u32) -> String {
    format!("audio/l16;rate={rate}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_rate_of_a_recording_and_nothing_else() {
        assert_eq!(speech_rate(Some(&speech_type(48_000))), Some(48_000));
        for other in [None, Some("audio/webm"), Some("audio/l16"), Some("audio/l16;rate=1"), Some("audio/l16;rate=999999")] {
            assert_eq!(speech_rate(other), None);
        }
    }
}
