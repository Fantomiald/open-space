//! Questions, buttons and news: what each linked bot is told of the sessions it follows (and of what a pipeline's
//! sessions wait for), on every tick, and what the buttons under those messages do.
//!
//! What was read before a message went may have changed by the time it is there (a button pressed, a box answered in
//! Snowkite), so the sessions are read again after each send.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use serde_json::{Value, json};
use shared::{
    accounts::messengers::messenger_name,
    lists::session_names::display_name,
    types::{LimitQuestion, MessengerProblem, OfficeEvent, PermissionDecision, SessionInfo, SessionState, Trigger, TriggerRunOutcome},
};
use tokio::task::spawn_local;

#[cfg(test)]
mod tests;

use super::{
    Choice, Messengers, Received, Seen, Shown, ShownRef, State, pressed_under,
    talk::{Failed, Follow, KeysOutcome, MAX_LABEL, Reach, in_app, mentions, question_keyboard, question_text, wait_message},
};
use crate::{
    base::text,
    i18n::st,
    messengers::chat::{Body, Button, ChatError, Filled, Form, Outgoing, Press},
};

/// What a press leaves of its buttons.
enum Pressed {
    /// they are done with
    Done,
    /// they stay, and the press is answered with this, if anything
    Stays(Option<&'static str>),
    /// they stay, and a form is the answer to the press
    Form,
}

/// The answer to a press.
enum Reply {
    Toast(Option<String>),
    /// given already: a form
    Form,
}

fn name_of(session: &SessionInfo) -> &str {
    display_name(&session.name, session.title.as_deref())
}

fn waits(sessions: &[SessionInfo], session_id: &str, request_id: &str) -> bool {
    sessions.iter().any(|session| session.id == session_id && session.permissions.iter().any(|each| each.request_id == request_id))
}

impl Messengers {
    /// What changed in the sessions, told to the linked bots.
    pub(super) async fn tell_bots(self: &Rc<Self>) {
        let sessions = self.host.sessions();
        let triggers = self.host.triggers();
        {
            let mut state = self.state.borrow_mut();
            let State { awaited, seen, forced, started, replied, answered_unfollowed, .. } = &mut *state;
            let session_of = |key: &str| key.split_once('|').and_then(|(_, id)| sessions.iter().find(|each| each.id == id));
            awaited.retain(|key, _| session_of(key).is_some_and(|session| session.state != SessionState::Closed));
            seen.retain(|key, _| session_of(key).is_some());
            forced.retain(|key, _| session_of(key).is_some());
            started.retain(|key| session_of(key).is_some());
            replied.retain(|key| session_of(key).is_some());
            answered_unfollowed.retain(|key| session_of(key).is_some());
        }
        self.tell_scripted().await;
        for (bot_id, _) in self.linked_bots() {
            match self.tell_bot(&bot_id, &sessions, &triggers).await {
                Ok(()) => {
                    if self.state.borrow().problems.get(&bot_id) == Some(&MessengerProblem::Chat) {
                        self.set_problem(&bot_id, None);
                    }
                }
                Err(error) if error.code == 403 => self.set_problem(&bot_id, Some(MessengerProblem::Chat)),
                Err(error) => self.host.log("messengers: cannot tell a bot", Some(&error.description)),
            }
        }
        self.tell_mentions(&triggers).await;
    }

    /// What became of the runs said to have started before they had. One the server no longer has is forgotten.
    async fn tell_scripted(&self) {
        let scripted = std::mem::take(&mut self.state.borrow_mut().scripted);
        for each in scripted {
            let Some(run) = self.host.run(&each.run_id) else { continue };
            if matches!(run.outcome, TriggerRunOutcome::Script | TriggerRunOutcome::Seat) {
                self.state.borrow_mut().scripted.push(each);
                continue;
            }
            if let Some(session_id) = &run.session_id {
                self.state.borrow_mut().started.insert(format!("{}|{session_id}", each.bot_id));
            }
            if run.outcome == TriggerRunOutcome::Failed {
                let said = (st().messengers.run_failed)(&each.name, run.error.as_deref().unwrap_or(run.outcome.as_str()));
                self.say(&each.bot_id, &said, None).await;
            }
        }
    }

    /// What one linked bot is told on a tick: a failure stops this bot only, the others are still told.
    async fn tell_bot(self: &Rc<Self>, bot_id: &str, sessions: &[SessionInfo], triggers: &[Trigger]) -> Result<(), ChatError> {
        let mut pending = HashSet::new();
        let mut now = self.host.sessions();
        for id in sessions.iter().map(|session| &session.id) {
            let Some(session) = now.iter().find(|each| &each.id == id).cloned() else { continue };
            let follow = self.follows(bot_id, &session, triggers);
            if follow.is_none() && !self.hears_waits(bot_id, &session) {
                continue;
            }
            for wait in &session.permissions {
                let key = format!("{bot_id}|{id}|{}", wait.request_id);
                pending.insert(key.clone());
                // answered while an earlier one was going: not sent at all
                if !self.state.borrow().sent.contains_key(&key) && waits(&now, id, &wait.request_id) {
                    self.send_wait(bot_id, &session, wait, &key).await?;
                    now = self.host.sessions();
                }
            }
            let Some(follow) = follow else { continue };
            let Some(session) = now.iter().find(|each| &each.id == id).cloned() else { continue };
            if self.news(bot_id, &session, &follow).await {
                now = self.host.sessions();
            }
        }
        for question in self.host.limit_questions() {
            let key = format!("{bot_id}|limit|{}", question.id);
            pending.insert(key.clone());
            if !self.state.borrow().sent.contains_key(&key) {
                self.send_limit(bot_id, &question, &key).await?;
            }
        }
        let other = format!("{bot_id}|");
        let gone: Vec<String> = self.state.borrow().sent.keys().filter(|key| key.starts_with(&other) && !pending.contains(*key)).cloned().collect();
        for key in gone {
            self.settle(bot_id, &key, st().messengers.answered_elsewhere).await;
        }
        Ok(())
    }

    /// The files a session sent since last time, and whether it finished or stopped on an error. True when something was
    /// sent.
    async fn news(&self, bot_id: &str, session: &SessionInfo, follow: &Follow) -> bool {
        let key = format!("{bot_id}|{}", session.id);
        let before = self.state.borrow().seen.get(&key).map(|seen| (seen.seq, seen.busy, seen.state.clone()));
        let after = before.as_ref().map_or(0.0, |before| before.0);
        let events = self.host.events(&session.id, after);
        let seq = events.last().map_or(after, |event| event.seq.0);
        let answered = self.answered(&key, &session.id);
        let busy = !answered && matches!(session.state, SessionState::Work | SessionState::Starting);
        self.state.borrow_mut().seen.insert(key.clone(), Seen { seq, busy, state: session.state.clone() });
        let name = name_of(session);
        let done = || (st().messengers.done)(name, &self.host.last_words(&session.id));
        let Some((_, was_busy, was)) = before else {
            if answered {
                self.tell(bot_id, &session.id, &done()).await;
            }
            return answered;
        };
        let mut sent_any = false;
        for event in events.iter().filter(|_| !follow.muted) {
            let OfficeEvent::Files { caption, files, .. } = &event.ev else { continue };
            for file in files {
                let Some(path) = file.stored.as_deref().filter(|stored| !stored.is_empty()).and_then(|stored| self.host.attachment(stored)) else { continue };
                let caption = format!("{name} : {}", caption.as_deref().unwrap_or(&file.title));
                let mut sent = Vec::new();
                let series = self.series(bot_id).await;
                let refused = self.captioned(&series, &path, &caption, &mut sent).await;
                drop(series);
                if let Err(Failed::Refused(error)) = refused {
                    self.host.log("messengers: cannot send a file", Some(&error.description));
                    if error.code == 413 {
                        let said = (st().messengers.file_not_taken)(name, &file.title, messenger_name(&self.kind_of(bot_id)));
                        sent.extend(self.say(bot_id, &said, None).await);
                    }
                }
                for message in sent {
                    self.remember(bot_id, message.id.as_ref(), &session.id);
                }
                sent_any = true;
            }
        }
        let said = if session.state == SessionState::Error && was != SessionState::Error {
            self.state.borrow_mut().awaited.remove(&key);
            (st().messengers.failed)(name)
        } else if answered || (follow.done && was_busy && session.state == SessionState::Wait && !self.host.quiet(&session.id)) {
            done()
        } else {
            return sent_any;
        };
        self.tell(bot_id, &session.id, &said).await;
        true
    }

    /// Whether the turn that takes what was passed to the session has ended: it is then awaited no longer.
    fn answered(&self, key: &str, session_id: &str) -> bool {
        let Some((mut after, mut started)) = self.state.borrow().awaited.get(key).map(|awaited| (awaited.after, awaited.started)) else { return false };
        for event in self.host.events(session_id, after) {
            match event.ev {
                OfficeEvent::Start { .. } => started = true,
                OfficeEvent::End { .. } if started => {
                    self.state.borrow_mut().awaited.remove(key);
                    return true;
                }
                _ => {}
            }
            after = event.seq.0;
        }
        if let Some(awaited) = self.state.borrow_mut().awaited.get_mut(key) {
            awaited.after = after;
            awaited.started = started;
        }
        false
    }

    /// Something about a session, a reply to which goes back to it.
    async fn tell(&self, bot_id: &str, session_id: &str, said: &str) {
        for message in self.say(bot_id, said, None).await {
            self.remember(bot_id, message.id.as_ref(), session_id);
        }
    }

    /// Whether a linked bot follows the session: someone can answer it from a chat (its keys too).
    pub fn followed_session(&self, session_id: &str) -> bool {
        let Some(session) = self.host.sessions().into_iter().find(|each| each.id == session_id) else { return false };
        let triggers = self.host.triggers();
        self.linked_bots().iter().any(|(bot_id, _)| self.follows(bot_id, &session, &triggers).is_some())
    }

    /// Tells the linked bots that follow the session (those told what it waits for) something about it: news of its pull
    /// requests.
    pub async fn tell_followers(&self, session_id: &str, said: &str) {
        let Some(session) = self.host.sessions().into_iter().find(|each| each.id == session_id) else { return };
        let triggers = self.host.triggers();
        for (bot_id, _) in self.linked_bots() {
            if self.follows(&bot_id, &session, &triggers).is_some() {
                self.tell(&bot_id, session_id, said).await;
            }
        }
    }

    /// A pipeline's agent or lead that ends a turn naming the user (`@Name`) wants them: its message goes to every linked
    /// chat, as a pipeline's KO does, and a reply to it goes back to that agent. Nobody follows a pipeline's sessions
    /// otherwise. A chat that follows the session already has the end of the turn; a turn is sent once.
    async fn tell_mentions(&self, triggers: &[Trigger]) {
        let user = self.host.user();
        let user = text::trim(&user);
        if user.is_empty() {
            return;
        }
        let sessions = self.host.sessions();
        for session in &sessions {
            let Some(team) = session.team.as_ref().filter(|_| session.state == SessionState::Wait) else { continue };
            {
                let mut state = self.state.borrow_mut();
                let since = state.since;
                let told = state.mentioned.get(&session.id).copied();
                if told.is_some_and(|told| told >= session.last_seq.0) {
                    continue;
                }
                state.mentioned.insert(session.id.clone(), session.last_seq.0);
                // there before the bots started: what it said then is not news
                if told.is_none() && session.created_at.0 < since {
                    continue;
                }
            }
            // the start and the end of its last text: a mention is at the one or the other
            let words = self.host.last_words(&session.id);
            let both: Vec<&str> = [session.last_message.as_str(), &words].into_iter().filter(|part| !part.is_empty()).collect();
            if !mentions(&both.join("\n"), user) {
                continue;
            }
            // sent once: the start is in the end already, unless there is no end
            let said = (st().messengers.mentioned)(&team.name, name_of(session), if words.is_empty() { &session.last_message } else { &words });
            for (bot_id, _) in self.linked_bots() {
                if !self.follows(&bot_id, session, triggers).is_some_and(|follow| follow.done) {
                    self.tell(&bot_id, &session.id, &said).await;
                }
            }
        }
        self.state.borrow_mut().mentioned.retain(|id, _| sessions.iter().any(|session| &session.id == id));
    }

    /// A usage limit's question, once per bot: one button per choice, answered for all its sessions.
    async fn send_limit(&self, bot_id: &str, question: &LimitQuestion, key: &str) -> Result<(), ChatError> {
        let options = self.host.limit_options(question);
        // only waiting left: nothing to ask
        let Some((title, body)) = self.host.limit_words(question).filter(|_| options.iter().any(|(_, choice)| choice != "wait")) else { return Ok(()) };
        let said = format!("{title}. {body}");
        let buttons: Vec<Vec<Button>> = options
            .iter()
            .enumerate()
            .map(|(index, (label, _))| vec![Button { text: text::slice(label, 0, Some(MAX_LABEL as i64)), callback_data: format!("l:{}:{index}", question.id) }])
            .collect();
        let shown: ShownRef = Rc::new(RefCell::new(Shown { chat_id: self.chat_of(bot_id), text: said.clone(), ..Shown::default() }));
        {
            let mut state = self.state.borrow_mut();
            state.limit_choices.insert(key.to_owned(), options.into_iter().map(|(_, choice)| choice).collect());
            state.sent.insert(key.to_owned(), shown.clone());
        }
        let series = self.series(bot_id).await;
        match self.message(&series, Outgoing { body: Body::new(&said), buttons: &buttons, reply_to: None }).await {
            Ok(message) => {
                let mut shown = shown.borrow_mut();
                shown.chat_id = Some(message.chat);
                shown.message_id = message.id.clone();
                shown.ids.extend(message.id);
                Ok(())
            }
            // not sent: asked again on a next tick
            Err(failed) => {
                let mut state = self.state.borrow_mut();
                state.sent.remove(key);
                state.limit_choices.remove(key);
                match failed {
                    Failed::Ended => Ok(()),
                    Failed::Refused(error) => Err(error),
                }
            }
        }
    }

    /// A button pressed: what it stands for is done, and the press answered with what there is to say of it.
    pub(super) async fn on_button(self: &Rc<Self>, bot_id: &str, button: Press) {
        let mut parts = button.data.split(':');
        let kind = parts.next().unwrap_or_default();
        let number = parts.next().unwrap_or_default();
        let value = parts.next().unwrap_or_default();
        let reply = match kind {
            "g" => Reply::Toast(self.answer_go(bot_id, &button, number, value == "go").await.map(str::to_owned)),
            "l" => Reply::Toast(self.answer_limit(bot_id, &button, number, value).await.map(str::to_owned)),
            _ => self.answer_choice(bot_id, &button, number, (kind, value, parts.next())).await,
        };
        if let Reply::Toast(toast) = reply {
            self.acknowledge(bot_id, &button.handle, toast.as_deref()).await;
        }
    }

    async fn acknowledge(&self, bot_id: &str, handle: &Value, toast: Option<&str>) {
        let answered = async {
            let Reach { app, account } = self.reach(bot_id)?;
            app.acknowledge(&account, handle, toast.filter(|said| !said.is_empty())).await
        };
        if let Err(error) = answered.await {
            self.host.log("messengers: cannot answer a button", Some(&error.description));
        }
    }

    /// The keys of a form, given to the wait whose button opened it.
    pub(super) async fn on_form(self: &Rc<Self>, bot_id: &str, filled: Filled) {
        let number = filled.data.split(':').nth(1).unwrap_or_default();
        let choice = self.state.borrow().choices.get(number).cloned();
        let key = choice.filter(|_| self.chat_of(bot_id).as_ref() == Some(&filled.chat)).and_then(|choice| {
            let choice = choice.borrow();
            let offered = choice.offered.as_ref().is_some_and(|offered| offered.contains(&filled.data));
            (choice.bot_id == bot_id && offered).then(|| format!("{bot_id}|{}|{}", choice.session_id, choice.request_id))
        });
        let Some(key) = key else { return self.acknowledge(bot_id, &filled.handle, Some(st().messengers.key_gone)).await };
        let values = filled.values.iter().map(|value| text::trim(value.expose())).filter(|value| !value.is_empty()).collect();
        match self.give_keys(bot_id, &key, Some(values)) {
            // settled at once: a tick meanwhile would say it was answered in Snowkite
            KeysOutcome::Settle(outcome) => {
                tokio::join!(self.settle(bot_id, &key, &outcome), self.acknowledge(bot_id, &filled.handle, None));
            }
            KeysOutcome::Say(said) => self.acknowledge(bot_id, &filled.handle, Some(&said)).await,
        }
    }

    async fn answer_limit(self: &Rc<Self>, bot_id: &str, button: &Press, question_id: &str, index: &str) -> Option<&'static str> {
        let expired = Some(st().messengers.expired);
        let key = format!("{bot_id}|limit|{question_id}");
        let chat = self.chat_of(bot_id);
        let choice = {
            let state = self.state.borrow();
            let pressed = state.sent.get(&key).is_some_and(|shown| pressed_under(button, chat.as_ref(), shown.borrow().message_id.as_ref()));
            let choice = index.parse::<usize>().ok().and_then(|index| state.limit_choices.get(&key)?.get(index).cloned());
            choice.filter(|_| pressed)
        };
        let Some(choice) = choice else { return expired };
        if !self.host.limit_answer(question_id, &choice) {
            return expired;
        }
        self.state.borrow_mut().limit_choices.remove(&key);
        self.settle(bot_id, &key, st().messengers.limit_done).await;
        None
    }

    /// A button of a permission, of keys or of a question.
    async fn answer_choice(self: &Rc<Self>, bot_id: &str, button: &Press, number: &str, asked: (&str, &str, Option<&str>)) -> Reply {
        let expired = || Reply::Toast(Some(st().messengers.expired.to_owned()));
        let chat = self.chat_of(bot_id);
        let choice = self.state.borrow().choices.get(number).cloned();
        let Some(choice) = choice.filter(|_| pressed_under(button, chat.as_ref(), button.message.as_ref())) else { return expired() };
        let (session_id, request_id) = {
            let choice = choice.borrow();
            // the app does not check a press against the message's buttons: without an Allow shown, none is taken
            let offered = choice.offered.as_ref().is_none_or(|offered| offered.contains(&button.data));
            if choice.bot_id != bot_id || !offered {
                return expired();
            }
            (choice.session_id.clone(), choice.request_id.clone())
        };
        let key = format!("{bot_id}|{session_id}|{request_id}");
        let shown = self.state.borrow().sent.get(&key).and_then(|shown| shown.borrow().message_id.clone());
        let waiting = waits(&self.host.sessions(), &session_id, &request_id);
        if !waiting || shown.is_none() || shown != button.message {
            // under an older message of a wait still there, the buttons of its last one stay good
            if !waiting {
                self.state.borrow_mut().choices.remove(number);
                self.settle(bot_id, &key, st().messengers.expired).await;
            }
            return expired();
        }
        match self.press(bot_id, number, &choice, asked, button).await {
            Ok(Pressed::Done) => {
                self.state.borrow_mut().choices.remove(number);
                Reply::Toast(None)
            }
            Ok(Pressed::Stays(toast)) => Reply::Toast(toast.map(str::to_owned)),
            Ok(Pressed::Form) => Reply::Form,
            Err(error) => Reply::Toast(Some(text::slice(&error, 0, Some(190)))),
        }
    }

    /// What a press on a request still shown does.
    async fn press(
        self: &Rc<Self>,
        bot_id: &str,
        number: &str,
        choice: &Rc<RefCell<Choice>>,
        (kind, value, at): (&str, &str, Option<&str>),
        button: &Press,
    ) -> Result<Pressed, String> {
        let expired = Pressed::Stays(Some(st().messengers.expired));
        let (session_id, request_id, questions, current) = {
            let choice = choice.borrow();
            (choice.session_id.clone(), choice.request_id.clone(), choice.questions.clone(), choice.answers.len())
        };
        let key = format!("{bot_id}|{session_id}|{request_id}");
        if kind == "k" {
            let names = self.state.borrow().key_waits.get(&key).map(|wait| wait.names.clone());
            let Some(names) = names else { return Ok(Pressed::Stays(Some(st().messengers.key_gone))) };
            let words = &st().messengers.key_form;
            let form = Form { title: (words.title)(names.len()), submit: words.give, cancel: words.cancel, data: &button.data, fields: &names };
            let Reach { app, account } = self.reach(bot_id).map_err(|error| error.description)?;
            app.open_form(&account, &button.handle, form).await.map_err(|error| error.description)?;
            return Ok(Pressed::Form);
        }
        if kind == "p" {
            let decided = &st().messengers.decided;
            let (decision, outcome) = match value {
                "allow" => (PermissionDecision::Allow, decided.allow),
                "deny" => (PermissionDecision::Deny, decided.deny),
                "always" => (PermissionDecision::Always, decided.always),
                _ => return Ok(expired),
            };
            self.host.answer(&session_id, &request_id, decision)?;
            self.settle(bot_id, &key, &in_app(outcome, &self.kind_of(bot_id))).await;
            return Ok(Pressed::Done);
        }
        let Some(questions) = questions.filter(|_| matches!(kind, "q" | "m" | "v")) else { return Ok(expired) };
        // a button of a question already answered says nothing of the one asked now
        let Some(question) = questions.get(current).filter(|_| at.and_then(|at| at.parse().ok()) == Some(current)) else { return Ok(expired) };
        let label = value.parse::<usize>().ok().and_then(|index| question.options.get(index)).map(|option| option.label.clone()).filter(|label| !label.is_empty());
        if let Some(label) = label.as_ref().filter(|_| kind == "m") {
            // several can be picked: ticked or unticked, sent with the last button
            let picked = {
                let mut choice = choice.borrow_mut();
                match choice.picked.iter().position(|each| each == label) {
                    Some(at) => drop(choice.picked.remove(at)),
                    None => choice.picked.push(label.clone()),
                }
                choice.picked.clone()
            };
            let shown = self.state.borrow().sent.get(&key).map(|shown| {
                let shown = shown.borrow();
                (shown.chat_id.clone(), shown.message_id.clone(), shown.text.clone())
            });
            if let Some((Some(chat), Some(message), said)) = shown {
                let buttons = question_keyboard(number, question, &picked, current);
                let Reach { app, account } = self.reach(bot_id).map_err(|error| error.description)?;
                app.edit_buttons(&account, &chat, &message, Body::new(&said), &buttons).await.map_err(|error| error.description)?;
            }
            return Ok(Pressed::Stays(None));
        }
        let answer = if kind == "v" { choice.borrow().picked.join(", ") } else { label.unwrap_or_default() };
        if answer.is_empty() {
            return Ok(Pressed::Stays(Some(st().messengers.pick_one)));
        }
        let finished = self.answer_question(bot_id, number, choice.clone(), answer).await?;
        Ok(if finished { Pressed::Done } else { Pressed::Stays(None) })
    }

    /// Answers the question a wait is at (a button, the ticked ones, or words replied to it). The next one takes the same
    /// message when that was the only one and the new text fits, else it comes as a request of its own. True once every
    /// question is answered and the session told.
    pub(super) async fn answer_question(self: &Rc<Self>, bot_id: &str, number: &str, choice: Rc<RefCell<Choice>>, answer: String) -> Result<bool, String> {
        let (session_id, request_id, questions, asked) = {
            let choice = choice.borrow();
            (choice.session_id.clone(), choice.request_id.clone(), choice.questions.clone().unwrap_or_default(), choice.answers.len())
        };
        let Some(question) = questions.get(asked) else { return Ok(false) };
        {
            let mut choice = choice.borrow_mut();
            choice.answers.insert(question.question.clone(), json!(answer));
            choice.picked.clear();
        }
        let key = format!("{bot_id}|{session_id}|{request_id}");
        let Some(next) = questions.get(asked + 1) else {
            let answers = choice.borrow().answers.clone();
            let said: Vec<String> = answers.values().filter_map(Value::as_str).map(str::to_owned).collect();
            // a pipeline's session the bot only hears the waits of: answering one does not make it follow its turns
            let triggers = self.host.triggers();
            let only_waits = self.host.sessions().iter().any(|each| each.id == session_id && each.team.is_some() && self.follows(bot_id, each, &triggers).is_none());
            self.host.reply(&session_id, &request_id, &Value::Object(answers))?;
            {
                let mut state = self.state.borrow_mut();
                let State { replied, answered_unfollowed, .. } = &mut *state;
                let answered = if only_waits { answered_unfollowed } else { replied };
                answered.insert(format!("{bot_id}|{session_id}"));
                state.choices.remove(number);
            }
            self.settle(bot_id, &key, &(st().messengers.answered)(&said.join(" · "))).await;
            return Ok(true);
        };
        let Some(shown) = self.state.borrow().sent.get(&key).cloned() else { return Ok(false) };
        let said = question_text(&format!("{}\n\n{}", (st().messengers.answered)(&answer), next.question), next);
        let (chat, message, pieces) = {
            let shown = shown.borrow();
            let (Some(chat), Some(message)) = (shown.chat_id.clone(), shown.message_id.clone()) else { return Ok(false) };
            (chat, message, shown.ids.len())
        };
        let Reach { app, account } = self.reach(bot_id).map_err(|error| error.description)?;
        if pieces > 1 || !app.fits(Body::new(&said)) {
            self.ask_next(bot_id, number, &choice, &shown, &answer).await;
            return Ok(false);
        }
        let buttons = question_keyboard(number, next, &[], asked + 1);
        if let Err(error) = app.edit(&account, &chat, &message, Body::new(&said), &buttons).await {
            // the message still asks the question before: its buttons keep answering that one
            choice.borrow_mut().answers.shift_remove(&question.question);
            return Err(error.description);
        }
        shown.borrow_mut().text = said;
        Ok(false)
    }

    /// The next question as a request of its own, the message of the one before closed with its answer.
    async fn ask_next(self: &Rc<Self>, bot_id: &str, number: &str, choice: &Rc<RefCell<Choice>>, before: &ShownRef, answer: &str) {
        let (session_id, request_id, asked) = {
            let choice = choice.borrow();
            (choice.session_id.clone(), choice.request_id.clone(), choice.answers.len())
        };
        let Some(session) = self.host.sessions().into_iter().find(|each| each.id == session_id) else { return };
        // answered meanwhile: the next tick says so
        let Some(wait) = session.permissions.iter().find(|each| each.request_id == request_id) else { return };
        self.close(bot_id, before, &(st().messengers.answered)(answer)).await;
        let draft = wait_message(&session, wait, number, None, asked);
        let key = format!("{bot_id}|{session_id}|{request_id}");
        // not waited for: a button is answered while the question is still on its way
        let sending = self.deliver(bot_id, &key, number, draft, Received::Session(session_id));
        let this = self.clone();
        spawn_local(async move {
            if let Err(error) = sending.await {
                this.host.log("messengers: cannot send the next question", Some(&error.description));
            }
        });
    }
}
