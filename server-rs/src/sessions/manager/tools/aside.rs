//! Side questions (/btw) about a session's conversation.

use std::cell::RefCell;
use std::rc::Rc;

use shared::types::{Aside, AsideExchange, AsideState, OwnMessage, ProviderCapability};

use crate::claude::asides::{AsideHandlers, AsideRequest, AsideResult};
use crate::i18n::{self, st};
use crate::sessions::manager::{Alarm, AsideEntry, SessionManager};

/// The answer of a side question is sent at most this often while it is written.
const ASIDE_EVERY_MS: u64 = 80;

fn asked_with(earlier: &[AsideExchange], question: &str) -> String {
    let earlier: Vec<_> = earlier.iter().map(|exchange| i18n::AsideExchange { question: &exchange.question, answer: &exchange.answer }).collect();
    (st().prompt.aside_reply)(&earlier, question)
}

impl SessionManager {
    /// Asks a side question about a session's conversation; one at a time per session, a new one replaces the last. A
    /// reply (`follow`) to the one answered is asked with the exchange so far: each side question is a fork that
    /// remembers none.
    pub fn aside(&self, id: &str, question: &str, follow: bool) -> Result<(), String> {
        self.require_can(id, &ProviderCapability::Aside)?;
        let info = self.session(id)?.snapshot();
        let ask = self.deps.ask_aside().ok_or_else(|| st().sessions.claude_missing.to_owned())?;
        let cwd = self.allowed(&info.cwd).ok_or_else(|| st().sessions.folder_gone.to_owned())?;
        let stop = self.state.borrow_mut().asides.get_mut(id).and_then(|last| last.stop.take());
        if let Some(stop) = stop {
            stop();
        }
        let earlier = {
            let state = self.state.borrow();
            let last = state.asides.get(id);
            let answered = last.filter(|last| follow && last.aside.state == AsideState::Answered).map(|last| &last.aside);
            answered.map(|last| {
                let mut earlier = last.earlier.clone().unwrap_or_default();
                earlier.push(AsideExchange { question: last.question.clone(), answer: last.answer.clone() });
                earlier
            })
        };
        // which question this is: what one put away or replaced still writes is dropped
        let asked = Rc::new(());
        let aside = Aside { question: question.to_owned(), answer: String::new(), state: AsideState::Asking, earlier: earlier.clone() };
        self.state.borrow_mut().asides.insert(id.to_owned(), AsideEntry { asked: asked.clone(), aside, stop: None });
        let request = AsideRequest {
            cwd: cwd.into(),
            session_id: info.conversation_id.unwrap_or_else(|| id.to_owned()),
            resume: info.resumable,
            model: info.model,
            untrusted: info.untrusted == Some(true),
            question: earlier.map_or_else(|| question.to_owned(), |earlier| asked_with(&earlier, question)),
        };
        // the next telling of an answer still being written
        let timer: Rc<RefCell<Option<Alarm>>> = Rc::default();
        let (written, due, mine) = ((self.this.clone(), id.to_owned()), timer.clone(), asked.clone());
        let on_text = Box::new(move |text: &str| {
            let (manager, id) = &written;
            let Some(manager) = manager.upgrade() else { return };
            if !manager.write_aside(id, &mine, |entry| entry.aside.answer = text.to_owned()) || due.borrow().is_some() {
                return;
            }
            let (id, told, mine) = (id.clone(), due.clone(), mine.clone());
            let alarm = manager.later(ASIDE_EVERY_MS, move |manager| {
                told.borrow_mut().take();
                manager.tell_aside(&id, &mine);
            });
            *due.borrow_mut() = Some(alarm);
        });
        let (ended, id_ended, mine) = (self.this.clone(), id.to_owned(), asked.clone());
        let on_end = Box::new(move |AsideResult { ok, text }| {
            timer.borrow_mut().take();
            let Some(manager) = ended.upgrade() else { return };
            let done = manager.write_aside(&id_ended, &mine, |entry| {
                entry.aside.answer = text;
                entry.aside.state = if ok { AsideState::Answered } else { AsideState::Failed };
                entry.stop = None;
            });
            if done {
                manager.tell_aside(&id_ended, &mine);
            }
        });
        let stop = ask(request, AsideHandlers { on_text, on_end });
        self.write_aside(id, &asked, |entry| {
            if entry.aside.state == AsideState::Asking {
                entry.stop = Some(stop);
            }
        });
        self.tell_aside(id, &asked);
        Ok(())
    }

    /// Changes the side question `asked` of a session; false when it was replaced or put away.
    fn write_aside(&self, id: &str, asked: &Rc<()>, change: impl FnOnce(&mut AsideEntry)) -> bool {
        let mut state = self.state.borrow_mut();
        let entry = state.asides.get_mut(id).filter(|entry| Rc::ptr_eq(&entry.asked, asked));
        entry.map(change).is_some()
    }

    fn tell_aside(&self, id: &str, asked: &Rc<()>) {
        let aside = self.state.borrow().asides.get(id).filter(|entry| Rc::ptr_eq(&entry.asked, asked)).map(|entry| entry.aside.clone());
        if let Some(aside) = aside {
            self.tell(OwnMessage::Aside { session_id: id.to_owned(), aside: Some(aside) });
        }
    }
}
