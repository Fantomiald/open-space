//! What one entry of a Claude Code transcript (or of its stream) says: the tokens of an answer, and the main conversation's
//! prompt cache followed answer after answer.

use jiff::Timestamp;
use shared::accounts::cache::{add_request, cache_request};
use shared::types::{CacheRequest, Num, SessionCache, Tokens};

use crate::base::json::{Value, as_number, as_string};

/// The tokens of an answer's usage (`message.usage` in the stream and the transcripts), and whether fast mode served it.
pub fn answer_usage(usage: &Value) -> (Tokens, bool) {
    let number = |value: &Value| Num(as_number(value, 0.0));
    let split = &usage["cache_creation"];
    let split_known = split.as_object().is_some_and(|split| !split.is_empty());
    let tokens = Tokens {
        input: number(&usage["input_tokens"]),
        output: number(&usage["output_tokens"]),
        cache_read: number(&usage["cache_read_input_tokens"]),
        cache_write_5m: number(if split_known { &split["ephemeral_5m_input_tokens"] } else { &usage["cache_creation_input_tokens"] }),
        cache_write_1h: number(&split["ephemeral_1h_input_tokens"]),
    };
    (tokens, usage["speed"] == "fast")
}

/// The time of a transcript's timestamp, epoch ms.
// ponytail: Claude Code writes ISO 8601 with its offset, the only form read here; Date.parse takes more
pub fn parse_time(stamp: &str) -> Option<i64> {
    stamp.parse::<Timestamp>().ok().map(Timestamp::as_millisecond)
}

/// How many answer ids a [`CacheTrail`] remembers: an answer's blocks come one after the other.
pub const TRAIL_IDS: usize = 20;

/// A transcript's main conversation (sub-agents left out) followed entry after entry, for its prompt cache: the cache
/// so far, when the last entry was written (a request is sent just after the entry before its answer), a compaction
/// waiting for the next answer, and the last answers' ids (Claude Code writes an answer once per block).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CacheTrail {
    pub cache: Option<SessionCache>,
    /// 0 before the first entry
    pub last_at: f64,
    pub compacted: bool,
    pub answered: Vec<String>,
}

/// Follows one transcript entry: the request it adds to the cache when it is a new answer of the main conversation.
pub fn follow_record(trail: &mut CacheTrail, record: &Value) -> Option<CacheRequest> {
    if record["isSidechain"] == true {
        return None;
    }
    let time = parse_time(as_string(&record["timestamp"], "")).map(|time| time as f64);
    let message = &record["message"];
    let usage = &message["usage"];
    let model = as_string(&message["model"], "");
    let id = as_string(&message["id"], "");
    let mut added = None;
    if record["type"] == "system" && record["subtype"] == "compact_boundary" {
        trail.compacted = true;
    } else if record["type"] == "assistant"
        && !model.is_empty()
        && model != "<synthetic>"
        && usage.as_object().is_some_and(|usage| !usage.is_empty())
        && !(!id.is_empty() && trail.answered.iter().any(|known| known == id))
    {
        if !id.is_empty() {
            trail.answered.push(id.to_owned());
            trail.answered.drain(..trail.answered.len().saturating_sub(TRAIL_IDS));
        }
        let (tokens, fast) = answer_usage(usage);
        let at = if trail.last_at == 0.0 { time.unwrap_or(0.0) } else { trail.last_at };
        let cache = add_request(trail.cache.as_ref(), cache_request(model, &tokens, at, fast), trail.compacted);
        trail.compacted = false;
        added = cache.requests.last().cloned();
        trail.cache = Some(cache);
    }
    if let Some(time) = time {
        trail.last_at = time;
    }
    added
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shared::types::CacheRebuildCause;

    use super::*;

    fn answer(id: &str, time: &str, read: u64, written: u64) -> Value {
        let usage = json!({ "input_tokens": 1, "output_tokens": 2, "cache_read_input_tokens": read, "cache_creation_input_tokens": written });
        json!({ "type": "assistant", "timestamp": time, "message": { "id": id, "model": "claude-opus-5-5", "usage": usage } })
    }

    #[test]
    fn follows_the_main_conversation_from_one_entry_to_the_next() {
        let mut trail = CacheTrail::default();
        let first = follow_record(&mut trail, &answer("m1", "2026-10-20T09:00:05.000Z", 0, 50_000)).unwrap();
        assert_eq!(first.at.0, 1_792_486_805_000.0, "no entry before it: its own time");
        assert_eq!(follow_record(&mut trail, &answer("m1", "2026-10-20T09:00:06Z", 0, 50_000)), None, "the same answer, its next block");
        let mut aside = answer("m2", "2026-10-20T09:00:07Z", 0, 9);
        aside["isSidechain"] = json!(true);
        assert_eq!((follow_record(&mut trail, &aside), trail.last_at), (None, 1_792_486_806_000.0), "a sub-agent leaves no trace");
        follow_record(&mut trail, &json!({ "type": "system", "subtype": "compact_boundary", "timestamp": "2026-10-20T09:00:08Z" }));
        follow_record(&mut trail, &json!({ "type": "user", "timestamp": "soon" }));
        let next = follow_record(&mut trail, &answer("m3", "2026-10-20T09:00:20Z", 100, 4_000)).unwrap();
        assert_eq!((next.at.0, next.rebuild.clone(), trail.compacted), (1_792_486_808_000.0, Some(CacheRebuildCause::Compact), false), "sent after the entry before it");
        for n in 0..TRAIL_IDS {
            follow_record(&mut trail, &answer(&format!("n{n}"), "2026-10-20T09:01:00Z", 100, 0));
        }
        assert_eq!(trail.answered.len(), TRAIL_IDS);
        assert_eq!(trail.answered[0], "n0", "the oldest ids are forgotten");
    }
}
