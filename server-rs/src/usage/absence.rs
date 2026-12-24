//! server/absence.ts: when the user was last seen, and the last time they stayed away.

use std::path::PathBuf;

use serde::Serialize;
use shared::types::{Absence, Num};

use crate::base::json::{self, Value, as_number};
use crate::base::stored_file::{read_stored_json, write_whole};

/// shared/absence.ts: how long without a sign makes an absence.
const ABSENCE_MS: f64 = 2.0 * 60.0 * 60_000.0;
const SAVE_EVERY_MS: f64 = 60_000.0;

pub struct AbsenceWatch {
    pub active_at: f64,
    pub absence: Option<Absence>,
    saved_at: f64,
    file: PathBuf,
    log: Box<dyn Fn(&str)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved<'a> {
    active_at: Num,
    absence: &'a Option<Absence>,
}

impl AbsenceWatch {
    pub fn new(file: PathBuf, log: Box<dyn Fn(&str)>, now: i64) -> Self {
        let mut watch = Self { active_at: now as f64, absence: None, saved_at: 0.0, file, log };
        let Some(saved) = read_stored_json(&watch.file, Value::is_object, |message| (watch.log)(message)) else {
            return watch;
        };
        let active_at = as_number(&saved["activeAt"], 0.0);
        if active_at > 0.0 {
            watch.active_at = active_at.min(watch.active_at);
        }
        let (from, to) = (as_number(&saved["absence"]["from"], 0.0), as_number(&saved["absence"]["to"], 0.0));
        if from > 0.0 && to > from {
            watch.absence = Some(Absence { from: Num(from), to: Num(to) });
        }
        watch
    }

    /// A sign of the user: the absence that just ended, if it was one.
    pub fn active(&mut self, now: i64) -> Option<Absence> {
        let from = self.active_at;
        self.active_at = now as f64;
        let back = self.active_at - from >= ABSENCE_MS;
        if back {
            self.absence = Some(Absence { from: Num(from), to: Num(self.active_at) });
        }
        if back || self.active_at - self.saved_at >= SAVE_EVERY_MS {
            self.save(now);
        }
        if back { self.absence.clone() } else { None }
    }

    pub fn save(&mut self, now: i64) {
        let text = json::stringify(&Saved { active_at: Num(self.active_at), absence: &self.absence });
        match write_whole(&self.file, &text) {
            Ok(()) => self.saved_at = now as f64,
            Err(error) => (self.log)(&format!("cannot save the last activity: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use shared::types::Num;

    use super::*;

    const AWAY: i64 = ABSENCE_MS as i64;

    fn watch(file: &std::path::Path, now: i64) -> AbsenceWatch {
        AbsenceWatch::new(file.to_owned(), Box::new(|_| {}), now)
    }

    fn span(from: i64, to: i64) -> Option<Absence> {
        Some(Absence { from: Num(from as f64), to: Num(to as f64) })
    }

    /// is an absence only after two hours without a sign
    #[test]
    fn is_an_absence_only_after_two_hours() {
        let folder = tempfile::tempdir().unwrap();
        let mut watch = watch(&folder.path().join("absence.json"), 1000);
        assert_eq!(watch.active(1000 + AWAY - 1), None);
        let from = watch.active_at as i64;
        assert_eq!(watch.active(from + AWAY), span(from, from + AWAY));
        assert_eq!(watch.active(from + AWAY + 1), None);
        assert_eq!(watch.absence, span(from, from + AWAY));
    }

    /// is counted across a restart
    #[test]
    fn is_counted_across_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("absence.json");
        watch(&file, 1000).active(2000 + AWAY);
        let mut again = watch(&file, 5 * AWAY);
        assert_eq!(again.active_at, (2000 + AWAY) as f64);
        assert_eq!(again.active(5 * AWAY), span(2000 + AWAY, 5 * AWAY));
    }

    #[test]
    fn saves_as_the_old_server_does_once_a_minute() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("absence.json");
        let mut watch = watch(&file, 1000);
        watch.active(70_000);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"activeAt":70000,"absence":null}"#);
        watch.active(129_999);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"activeAt":70000,"absence":null}"#, "less than a minute later");
        watch.active(130_000);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"activeAt":130000,"absence":null}"#);
        watch.active(130_000 + AWAY);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!(r#"{{"activeAt":{0},"absence":{{"from":130000,"to":{0}}}}}"#, 130_000 + AWAY), "an absence is saved at once");
    }

    #[test]
    fn takes_nothing_wrong_from_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("absence.json");
        for saved in ["", "{", "[1]", r#"{"activeAt":-5,"absence":{"from":9,"to":9}}"#, r#"{"activeAt":"soon","absence":{"from":0,"to":9}}"#, r#"{"activeAt":99000}"#] {
            std::fs::write(&file, saved).unwrap();
            let read = watch(&file, 5000);
            assert_eq!((read.active_at, read.absence), (5000.0, None), "{saved}");
        }
    }

    #[test]
    fn says_when_the_last_activity_cannot_be_saved() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("absence.json");
        let told = Rc::new(RefCell::new(Vec::new()));
        let log = told.clone();
        let mut watch = AbsenceWatch::new(file.clone(), Box::new(move |message: &str| log.borrow_mut().push(message.to_owned())), 1000);
        std::fs::create_dir_all(file.join("in the way")).unwrap();
        watch.save(1000);
        assert!(told.borrow()[0].starts_with("cannot save the last activity: "), "{:?}", told.borrow());
    }
}
