//! The toasts, and those this window raised itself, kept for Settings > Logs (`src/state/logs.ts`).

use super::{Change, Click, Toast};
use crate::protocol::{LogEntry, LogLevel, LogSource};
use crate::rules::redact::redact;

/// On screen at once.
const SHOWN: usize = 4;
const KEPT: usize = 200;

impl Click<'_> {
    /// A toast of this window's own.
    pub fn toast(&mut self, kind: LogLevel, text: &str) {
        let ui = &mut self.desk.ui;
        ui.shown_toasts.push(LogEntry { at: 0.0, level: kind.clone(), source: LogSource::Toast, text: redact(text, &[] as &[&str], None) });
        ui.shown_toasts.drain(..ui.shown_toasts.len().saturating_sub(KEPT));
        self.changed(Change::Logs);
        self.put_toast(kind, text);
    }

    /// One on screen: the same words again only come back to the end.
    pub(super) fn put_toast(&mut self, kind: LogLevel, text: &str) {
        self.desk.toast_id += 1;
        let toasts = &mut self.desk.ui.toasts;
        toasts.retain(|toast| toast.kind != kind || toast.text != text);
        toasts.push(Toast { id: self.desk.toast_id, kind, text: text.to_owned(), until: None });
        toasts.drain(..toasts.len().saturating_sub(SHOWN));
        self.changed(Change::Toasts);
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.desk.ui.toasts.retain(|toast| toast.id != id);
        self.changed(Change::Toasts);
    }

    /// The time, in milliseconds: a toast new to it starts its count, one whose count is over goes.
    pub fn tick(&mut self, now: f64) {
        for line in self.desk.ui.shown_toasts.iter_mut().filter(|line| line.at == 0.0) {
            line.at = now;
        }
        for toast in &mut self.desk.ui.toasts {
            let lasts = if toast.kind == LogLevel::Error { 8000.0 } else { 4500.0 };
            toast.until.get_or_insert(now + lasts);
        }
        let before = self.desk.ui.toasts.len();
        self.desk.ui.toasts.retain(|toast| toast.until.is_none_or(|until| until > now));
        if self.desk.ui.toasts.len() != before {
            self.changed(Change::Toasts);
        }
    }
}
