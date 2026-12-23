//! The toasts this window raised itself, merged with the server's lines, which hold every toast the server sent (logs.ts).
//! Both are redacted.

use crate::protocol::{LogEntry, LogLevel, LogSource};
use crate::rules::redact::redact;

pub const MAX_SHOWN_TOASTS: usize = 200;

/// The window's own toasts, with this one added (redacted), the last [`MAX_SHOWN_TOASTS`] only.
pub fn keep_toast(shown: &[LogEntry], level: LogLevel, text: &str, at: f64) -> Vec<LogEntry> {
    let added = LogEntry { at, level, source: LogSource::Toast, text: redact(text, &[] as &[&str], None) };
    let kept = &shown[(shown.len() + 1).saturating_sub(MAX_SHOWN_TOASTS)..];
    kept.iter().cloned().chain([added]).collect()
}

/// The lines of Settings > Logs, newest first: the server's and the window's own toasts.
pub fn log_lines(shown: &[LogEntry], server: &[LogEntry]) -> Vec<LogEntry> {
    let mut lines: Vec<LogEntry> = server.iter().chain(shown).cloned().collect();
    lines.sort_by(|a, b| b.at.total_cmp(&a.at));
    lines
}
