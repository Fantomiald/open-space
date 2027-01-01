//! Tags, automatic ones included, and the headline of a finished turn.

use std::rc::Rc;

use futures_util::future::join_all;
use shared::lists::cuts::visible_events;
use shared::lists::tags::is_saved_tag;
use shared::types::{Language, OfficeEvent};
use tokio::task::spawn_local;

use crate::base::text;
use crate::claude::asides::{RESULT_TRIES, awaits_result};
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

/// Lets the next writing of results go, whatever ends this one.
struct Writing<'a>(&'a SessionManager);

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        self.0.state.borrow_mut().writing_results = false;
    }
}

/// What a message says of its subject: a slash command only by what follows its name.
fn subject_of(message: &str) -> &str {
    match text::trim(message).strip_prefix('/') {
        Some(command) => text::trim(command.find(char::is_whitespace).map_or("", |end| &command[end..])),
        None if text::trim(message).is_empty() => "",
        None => message,
    }
}

impl SessionManager {
    /// A new conversation without tags gets one from its first message, a little later, unless the user put some
    /// meanwhile. A slash command alone, or a message without words, leaves it to the next one.
    pub(crate) fn tag_from_first_message(&self, session: &Session, message: &str) {
        let info = session.snapshot();
        if !self.state.borrow().awaiting_tag.contains(&info.id) {
            return;
        }
        let subject = subject_of(message);
        if subject.is_empty() {
            return;
        }
        self.state.borrow_mut().awaiting_tag.remove(&info.id);
        let Some(tagger) = self.deps.tagger(info.provider.as_deref().unwrap_or("claude")) else { return };
        if !self.deps.auto_tag() || info.manual.is_some_and(|manual| manual.tags) || info.auto_tag.is_some() {
            return;
        }
        let choices = self.deps.tag_choices();
        let asked = tagger(subject, &self.deps.tag_rule(), &choices);
        let (manager, id) = (self.this.clone(), info.id);
        spawn_local(async move {
            let (Some(tag), Some(manager)) = (asked.await, manager.upgrade()) else { return };
            let Some(current) = manager.get(&id) else { return };
            let now = current.snapshot();
            if tag.is_empty() || now.manual.is_some_and(|manual| manual.tags) || now.auto_tag.is_some() {
                return;
            }
            let fallback = manager.deps.tag_fallback();
            if fallback == "set" || is_saved_tag(&choices, &tag) {
                current.add_auto_tag(&tag);
            } else if fallback == "suggest" {
                current.suggest_tag(Some(tag));
            }
            manager.save();
        });
    }

    pub fn set_tags(&self, id: &str, tags: &[String], by_hand: bool) -> Result<(), String> {
        self.session(id)?.set_tags(tags, by_hand);
        Ok(())
    }

    /// The user filed it in a section by hand.
    pub fn section_by_hand(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.section_by_hand();
        }
    }

    pub fn dismiss_suggested_tag(&self, id: &str) -> Result<(), String> {
        self.session(id)?.suggest_tag(None);
        self.save();
        Ok(())
    }

    /// Renames a tag on every session that has it, and on the conversations kept after theirs left.
    pub fn rename_tag(&self, from: &str, to: &str) -> Result<(), String> {
        for session in self.all() {
            session.rename_tag(from, to);
        }
        self.state.borrow_mut().conversation_tags.rename_tag(from, to).map_err(|error| error.to_string())
    }

    /// Writes what the finished sessions nobody read came to, asked at most twice a turn.
    pub async fn write_results(&self, since: f64, language: &Language) {
        if std::mem::replace(&mut self.state.borrow_mut().writing_results, true) {
            return;
        }
        let _writing = Writing(self);
        let mut queues: Vec<(String, Vec<Rc<Session>>)> = Vec::new();
        for session in self.all() {
            let agent = session.snapshot().provider.as_deref().unwrap_or("claude").to_owned();
            match queues.iter_mut().find(|(each, _)| *each == agent) {
                Some((_, queue)) => queue.push(session),
                None => queues.push((agent, vec![session])),
            }
        }
        // a slow agent keeps only its own sessions waiting
        join_all(queues.into_iter().map(|(_, queue)| self.write_results_of(queue, since, language))).await;
    }

    async fn write_results_of(&self, queue: Vec<Rc<Session>>, since: f64, language: &Language) {
        for session in queue {
            let info = session.snapshot();
            let turns = info.turns.0;
            let tried = self.state.borrow().result_tries.get(&info.id).filter(|(turn, _)| *turn == turns).map_or(0, |(_, count)| *count);
            if !awaits_result(&info, since) || tried >= RESULT_TRIES {
                continue;
            }
            let Some(writer) = self.deps.result_writer(info.provider.as_deref().unwrap_or("claude")) else { continue };
            self.state.borrow_mut().result_tries.insert(info.id.clone(), (turns, tried + 1));
            let said = self.said_in_last_turn(&info.id);
            if said.is_empty() {
                continue;
            }
            let Some(text) = writer(&said, language).await.filter(|text| !text.is_empty()) else { continue };
            if !self.get(&info.id).is_some_and(|now| Rc::ptr_eq(&now, &session)) || session.snapshot().turns.0 != turns {
                continue;
            }
            session.set_result(&text, turns);
            self.save();
        }
    }

    fn said_in_last_turn(&self, id: &str) -> String {
        let log = self.state.borrow().logs.get(id).cloned();
        let events = visible_events(&log.map(|log| log.in_memory()).unwrap_or_default());
        let start = events.iter().rposition(|logged| matches!(logged.ev, OfficeEvent::Start { .. })).map_or(0, |at| at + 1);
        let said = events[start..].iter().filter_map(|logged| match &logged.ev {
            OfficeEvent::Say { who, text, .. } if who == "chef" => Some(text.as_str()),
            _ => None,
        });
        said.collect::<Vec<_>>().join("\n\n")
    }
}
