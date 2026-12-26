//! What the server says of the dictation's model, and how a piece of speech is named (shared/dictation.ts).

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationProblem {
    Network,
    Disk,
    Damaged,
    /// there is none on the server's computer: nothing to install here would help
    Node,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum DictationModel {
    Missing { total: u64, can_install: bool, problem: Option<DictationProblem> },
    Installing { total: u64, can_install: bool, received: u64 },
    Ready,
}

pub fn speech_type(rate: u32) -> String {
    format!("audio/l16;rate={rate}")
}

pub fn speech_rate(content_type: &str) -> Option<u32> {
    let digits = content_type.strip_prefix("audio/l16;rate=")?;
    let shaped = (4..=6).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|rate| shaped && (8000..=192_000).contains(rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_is_read_as_the_server_says_it() {
        let read = |raw: &str| serde_json::from_str::<DictationModel>(raw).unwrap();
        assert_eq!(read(r#"{"state":"ready"}"#), DictationModel::Ready);
        assert_eq!(read(r#"{"state":"installing","total":9,"canInstall":true,"received":4}"#), DictationModel::Installing { total: 9, can_install: true, received: 4 });
        let missing = read(r#"{"state":"missing","total":9,"canInstall":false,"problem":"disk"}"#);
        assert_eq!(missing, DictationModel::Missing { total: 9, can_install: false, problem: Some(DictationProblem::Disk) });
    }

    #[test]
    fn speech_is_named_by_its_rate() {
        assert_eq!(speech_type(48_000), "audio/l16;rate=48000");
        assert_eq!(speech_rate("audio/l16;rate=48000"), Some(48_000));
        assert_eq!(speech_rate("audio/l16;rate=8000"), Some(8000));
        for other in ["audio/l16;rate=7999", "audio/l16;rate=200000", "audio/l16;rate=999", "audio/wav", "audio/l16;rate=48000;x", ""] {
            assert_eq!(speech_rate(other), None, "{other}");
        }
    }
}
