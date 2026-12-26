//! What Settings > Logs shows of the server: its last errors and the toasts it sent, in memory only (gone at a restart).
//! Each line is redacted as it is kept, with the values the server knows to be keys at that moment, and again in `list`,
//! with those it knows then: a key learnt after the line still never goes out.

use std::cell::RefCell;
use std::collections::VecDeque;

use serde::Serialize;

// ponytail: these two are shared/protocol.ts's: take those of the shared crate once it has them
pub const MAX_SERVER_LOG: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Server,
    Toast,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LogEntry {
    pub at: i64,
    pub level: Level,
    pub source: Source,
    pub text: String,
}

/// Masks the keys of a text (`redactor` of shared/redact.ts, its patterns built once).
pub type Redactor = Box<dyn Fn(&str) -> String>;
/// Builds one for these known values and this home folder, written "~".
pub type MakeRedactor = Box<dyn Fn(&[String], &str) -> Redactor>;
/// What hears of a line just kept.
pub type OnAdd = Box<dyn Fn(&LogEntry)>;

pub struct ServerLogOptions {
    /// the values to mask wherever they appear: the server's secret, the MCP key, the keys the user gave
    pub known: Box<dyn Fn() -> Vec<String>>,
    pub redactor: MakeRedactor,
    pub home: String,
    /// a line just kept, redacted, for the open pages (not called for a line added with `live` false)
    pub on_add: Option<OnAdd>,
    pub now: Box<dyn Fn() -> i64>,
    pub max: usize,
}

pub struct ServerLog {
    options: ServerLogOptions,
    entries: RefCell<VecDeque<LogEntry>>,
}

impl ServerLog {
    pub fn new(options: ServerLogOptions) -> Self {
        Self { options, entries: RefCell::default() }
    }

    pub fn add(&self, level: Level, source: Source, text: &str) {
        self.add_with(level, source, text, true, None);
    }

    /// `live` false: kept, but not handed to `on_add` (a failure of the pages' connection itself, which must not loop).
    /// `known`: the keys known now, when the caller already has them (a toast masks them on its way out too).
    pub fn add_with(&self, level: Level, source: Source, text: &str, live: bool, known: Option<&[String]>) {
        let redact = match known {
            Some(known) => (self.options.redactor)(known, &self.options.home),
            None => self.redact_now(),
        };
        let entry = LogEntry { at: (self.options.now)(), level, source, text: redact(text) };
        {
            let mut entries = self.entries.borrow_mut();
            entries.push_back(entry.clone());
            while entries.len() > self.options.max {
                entries.pop_front();
            }
        }
        // redacted with the keys known this very moment: sent as it is
        if let Some(on_add) = self.options.on_add.as_ref().filter(|_| live) {
            on_add(&entry);
        }
    }

    /// The lines kept, oldest first, redacted again with the keys known now.
    pub fn list(&self) -> Vec<LogEntry> {
        let redact = self.redact_now();
        self.entries.borrow().iter().map(|entry| LogEntry { text: redact(&entry.text), ..entry.clone() }).collect()
    }

    pub fn clear(&self) {
        self.entries.borrow_mut().clear();
    }

    fn redact_now(&self) -> Redactor {
        (self.options.redactor)(&(self.options.known)(), &self.options.home)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// A log with the keys held in the returned cell, and a stand-in redactor: the keys as they are, and the home folder.
    fn log(max: usize, on_add: Option<OnAdd>) -> (ServerLog, Rc<RefCell<Vec<String>>>) {
        let known = Rc::new(RefCell::new(Vec::new()));
        let shared = known.clone();
        let options = ServerLogOptions {
            known: Box::new(move || shared.borrow().clone()),
            redactor: Box::new(|known, home| {
                let (known, home) = (known.to_vec(), home.to_owned());
                Box::new(move |text| known.iter().fold(text.replace(&home, "~"), |text, key| text.replace(key, "•••")))
            }),
            home: "/srv/me".to_owned(),
            on_add,
            now: Box::new(|| 42),
            max,
        };
        (ServerLog::new(options), known)
    }

    /// keeps the last MAX_SERVER_LOG lines, dropping the oldest
    #[test]
    fn keeps_the_last_lines() {
        let (log, _) = log(MAX_SERVER_LOG, None);
        for index in 0..=MAX_SERVER_LOG {
            log.add(Level::Error, Source::Server, &format!("line {index}"));
        }
        let kept = log.list();
        assert_eq!(kept.len(), MAX_SERVER_LOG);
        assert_eq!((kept[0].text.as_str(), kept[kept.len() - 1].text.as_str()), ("line 1", "line 500"));
    }

    /// masks the keys known when the line comes, before keeping it
    #[test]
    fn masks_the_keys_known_when_the_line_comes() {
        let (log, known) = log(10, None);
        *known.borrow_mut() = vec!["later-key".to_owned()];
        log.add(Level::Error, Source::Toast, "refused later-key in /srv/me/app");
        // forgotten since: the line was kept masked
        known.borrow_mut().clear();
        assert_eq!(log.list()[0].text, "refused ••• in ~/app");
    }

    /// masks a key learnt after the line was kept, when the line leaves
    #[test]
    fn masks_a_key_learnt_later() {
        let (log, known) = log(10, None);
        log.add(Level::Error, Source::Server, "mods-env.json holds late-key");
        *known.borrow_mut() = vec!["late-key".to_owned()];
        assert_eq!(log.list()[0].text, "mods-env.json holds •••");
    }

    #[test]
    fn hands_a_live_line_to_the_pages_redacted() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let told = heard.clone();
        let (log, known) = log(10, Some(Box::new(move |entry| told.borrow_mut().push(entry.clone()))));
        *known.borrow_mut() = vec!["not-this".to_owned()];
        log.add_with(Level::Info, Source::Toast, "kept only", false, None);
        log.add_with(Level::Info, Source::Toast, "sent not-this abc", true, Some(&["abc".to_owned()]));
        let sent = LogEntry { at: 42, level: Level::Info, source: Source::Toast, text: "sent not-this •••".to_owned() };
        assert_eq!(*heard.borrow(), [sent]);
        assert_eq!(super::super::json::stringify(&heard.borrow()[0]), r#"{"at":42,"level":"info","source":"toast","text":"sent not-this •••"}"#);
        assert_eq!(log.list().len(), 2);
        log.clear();
        assert!(log.list().is_empty());
    }
}
