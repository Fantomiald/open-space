//! The toasts on screen. Those this window raised itself are also kept for Settings > Logs, by `accounts`, once
//! the time is known.

use super::{Change, Click, Toast};
use crate::protocol::LogLevel;

/// On screen at once.
const SHOWN: usize = 4;

impl Click<'_> {
    /// A toast of this window's own.
    pub fn toast(&mut self, kind: LogLevel, text: &str) {
        self.desk.unlogged.push((kind.clone(), text.to_owned()));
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

    /// A toast new to the time (milliseconds) starts its count, one whose count is over goes.
    pub(in crate::state) fn expire(&mut self, now: f64) {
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
