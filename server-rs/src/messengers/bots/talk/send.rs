//! What goes out: every message of a bot in its turn, long texts whole, and the requests with their buttons.

use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use serde_json::{Value, json};
use shared::{
    lists::plain_formats::without_formats,
    types::{PermissionPrompt, Secret, SessionInfo},
};
use tokio::{
    sync::{OwnedMutexGuard, watch},
    task::spawn_local,
    time::{Instant, sleep_until},
};

use super::words::{Button, Draft, wait_message};
use super::{choice_id, take_turn};
use crate::{
    base::text,
    i18n::st,
    messengers::{
        bots::{Choice, KEPT_REPLIES, KeyWait, Messengers, Received, Shown, ShownRef},
        telegram::{self, TelegramError, TelegramMessage},
    },
};

/// Past this many messages, a text goes as a file.
const MAX_PARTS: usize = 8;

/// Why a message of a series did not go.
pub(in crate::messengers::bots) enum Failed {
    /// the chat is no longer to be written to: the series stops there
    Ended,
    Telegram(TelegramError),
}

impl From<TelegramError> for Failed {
    fn from(error: TelegramError) -> Self {
        Self::Telegram(error)
    }
}

/// The messages of a bot sent one after the other, to the chat it had when they were asked for.
pub(in crate::messengers::bots) struct Series {
    bot_id: String,
    chat: Option<i64>,
    _turn: OwnedMutexGuard<()>,
}

/// A text this long is a file wherever it is cut. Cutting all of a huge one to count its pieces blocks the server for
/// seconds.
fn parts_of(source: &str) -> Vec<String> {
    if text::len(source) > MAX_PARTS * telegram::PIECE {
        return Vec::new();
    }
    let parts = telegram::pieces(source);
    if parts.len() > MAX_PARTS { Vec::new() } else { parts }
}

/// A text as Telegram takes it; `raw`: as written.
fn message_body(source: &str, raw: bool) -> Value {
    if raw { json!({ "text": source }) } else { serde_json::to_value(telegram::formatted(source)).unwrap_or_default() }
}

impl Messengers {
    /// A method of the Bot API for this bot, with its token as it is now.
    pub(in crate::messengers::bots) async fn api(&self, bot_id: &str, method: &str, body: &Value) -> Result<Value, TelegramError> {
        let token = self.token(bot_id).ok_or_else(|| TelegramError::new(0, "the bot was removed"))?;
        self.telegram.call(&token, method, body).await
    }

    pub(super) fn token(&self, bot_id: &str) -> Option<Secret> {
        self.state.borrow().bots.iter().find(|bot| bot.id == bot_id).map(|bot| bot.token.clone())
    }

    pub(in crate::messengers::bots) fn chat_of(&self, bot_id: &str) -> Option<i64> {
        self.state.borrow().bots.iter().find(|bot| bot.id == bot_id).and_then(|bot| bot.chat_id)
    }

    /// Waits for the bot's earlier series, so that the messages of two never mix. A series never starts another one while
    /// it holds its turn: it would wait for itself.
    pub(in crate::messengers::bots) async fn series(&self, bot_id: &str) -> Series {
        let chat = self.chat_of(bot_id);
        let turn = take_turn(&mut self.state.borrow_mut().outbox, bot_id);
        Series { bot_id: bot_id.to_owned(), chat, _turn: turn.lock_owned().await }
    }

    /// The token and chat to write with, after the pause Telegram asks for between two messages. The series ends when the
    /// bot was removed, linked to another chat, or the bots stopped.
    async fn due(&self, series: &Series) -> Result<(Secret, i64), Failed> {
        let chat = series.chat.ok_or(Failed::Ended)?;
        // a group takes 20 messages a minute
        let gap = Duration::from_millis(telegram::GAP_MS * if chat < 0 { 3 } else { 1 });
        let last = self.state.borrow().last_sent.get(&format!("{}|{chat}", series.bot_id)).copied();
        if let Some(last) = last {
            sleep_until(last + gap).await;
        }
        let stopped = self.state.borrow().stopped;
        match self.token(&series.bot_id) {
            Some(token) if !stopped && self.chat_of(&series.bot_id) == Some(chat) => Ok((token, chat)),
            _ => Err(Failed::Ended),
        }
    }

    fn went(&self, series: &Series) {
        let key = format!("{}|{}", series.bot_id, series.chat.unwrap_or_default());
        self.state.borrow_mut().last_sent.insert(key, Instant::now());
    }

    pub(in crate::messengers::bots) async fn message(&self, series: &Series, mut body: Value) -> Result<TelegramMessage, Failed> {
        let (token, chat) = self.due(series).await?;
        body["chat_id"] = json!(chat);
        let sent = self.telegram.call(&token, "sendMessage", &body).await;
        self.went(series);
        serde_json::from_value(sent?).map_err(|_| TelegramError::new(0, "Telegram answered something else than a message").into())
    }

    async fn text_file(&self, series: &Series, name: &str, content: &str) -> Result<TelegramMessage, Failed> {
        let (token, chat) = self.due(series).await?;
        let sent = self.telegram.send_text(&token, chat, name, content, "", None).await;
        self.went(series);
        Ok(sent?)
    }

    async fn file(&self, series: &Series, file: &Path, caption: &str) -> Result<TelegramMessage, Failed> {
        let (token, chat) = self.due(series).await?;
        let sent = self.telegram.send_file(&token, chat, file, caption, None).await;
        self.went(series);
        Ok(sent?)
    }

    /// A text, whole, within a series: numbered messages when it is long, a file past MAX_PARTS of them. What went is added
    /// to `sent`.
    pub(in crate::messengers::bots) async fn send_whole(&self, series: &Series, source: &str, sent: &mut Vec<TelegramMessage>, reply_to: Option<i64>) -> Result<(), Failed> {
        let source = without_formats(source);
        let parts = parts_of(&source);
        let body = |part: &str, first: bool| {
            let mut body = message_body(part, false);
            if let Some(message) = reply_to.filter(|_| first) {
                body["reply_parameters"] = json!({ "message_id": message, "allow_sending_without_reply": true });
            }
            body
        };
        if parts.is_empty() {
            // what the first piece would hold, without its number, then all of it in the file
            let start = telegram::split(&text::slice(&source, 0, Some(2 * telegram::PIECE as i64)), telegram::PIECE - 8).into_iter().next().unwrap_or_default();
            sent.push(self.message(series, body(&format!("{start}\n\n{}", st().messengers.continued_in_file), true)).await?);
            sent.push(self.text_file(series, "message.txt", &source).await?);
            return Ok(());
        }
        for (index, part) in parts.iter().enumerate() {
            sent.push(self.message(series, body(part, index == 0)).await?);
        }
        Ok(())
    }

    /// A file and its caption, within a series: a caption too long for Telegram goes first, as any text, and the file bare.
    pub(in crate::messengers::bots) async fn captioned(&self, series: &Series, file: &Path, caption: &str, sent: &mut Vec<TelegramMessage>) -> Result<(), Failed> {
        let long = text::len(caption) > telegram::MAX_CAPTION;
        if long {
            self.send_whole(series, caption, sent, None).await?;
        }
        sent.push(self.file(series, file, if long { "" } else { caption }).await?);
        Ok(())
    }

    /// A text of the bot to its chat, if it has one; what Telegram refused is logged. The messages that went.
    pub(in crate::messengers::bots) async fn say(&self, bot_id: &str, source: &str, reply_to: Option<i64>) -> Vec<TelegramMessage> {
        let mut sent = Vec::new();
        if self.chat_of(bot_id).is_none() {
            return sent;
        }
        let series = self.series(bot_id).await;
        if let Err(Failed::Telegram(error)) = self.send_whole(&series, source, &mut sent, reply_to).await {
            self.host.log("messengers: cannot send", Some(&error.description));
        }
        sent
    }

    pub(in crate::messengers::bots) fn remember(&self, bot_id: &str, message_id: i64, session_id: &str) {
        self.state.borrow_mut().about.set(format!("{bot_id}|{message_id}"), session_id.to_owned());
    }

    fn remember_keys(&self, bot_id: &str, message_id: i64, wait_key: &str) {
        let mut state = self.state.borrow_mut();
        state.key_messages.set(format!("{bot_id}|{message_id}"), wait_key.to_owned());
        let Some(bot) = state.bots.iter_mut().find(|bot| bot.id == bot_id) else { return };
        let requests = bot.key_requests.get_or_insert_default();
        requests.push(message_id);
        requests.drain(..requests.len().saturating_sub(KEPT_REPLIES));
        drop(state);
        self.write();
    }

    /// The wait a request for keys was about; "" when only the disk remembers it (before a restart): no longer awaited.
    pub(super) fn key_request_at(&self, bot_id: &str, message_id: i64) -> Option<String> {
        let state = self.state.borrow();
        let kept = || state.bots.iter().any(|bot| bot.id == bot_id && bot.key_requests.as_ref().is_some_and(|requests| requests.contains(&message_id)));
        state.key_messages.get(&format!("{bot_id}|{message_id}")).cloned().or_else(|| kept().then(String::new))
    }

    fn arrived(&self, bot_id: &str, shown: &ShownRef, message: &TelegramMessage, said: &str) {
        {
            let mut shown = shown.borrow_mut();
            shown.chat_id = message.chat.id;
            said.clone_into(&mut shown.text);
            shown.ids.push(message.message_id);
        }
        self.received(bot_id, shown, message.message_id);
    }

    /// What a request's message is remembered for.
    fn received(&self, bot_id: &str, shown: &ShownRef, message_id: i64) {
        let received = shown.borrow().received.clone();
        match received {
            Some(Received::Session(session)) => self.remember(bot_id, message_id, &session),
            Some(Received::Keys(wait)) => self.remember_keys(bot_id, message_id, &wait),
            None => {}
        }
    }

    async fn request_message(&self, series: &Series, shown: &ShownRef, said: &str, buttons: &[Vec<Button>]) -> Result<(), Failed> {
        let mut body = message_body(said, shown.borrow().raw);
        if !buttons.is_empty() {
            body["reply_markup"] = json!({ "inline_keyboard": buttons });
        }
        let message = self.message(series, body).await?;
        self.arrived(&series.bot_id, shown, &message, said);
        Ok(())
    }

    /// A request, in one series: its text whole, in numbered messages with the buttons under the last, each sent once the
    /// one before is there; past MAX_PARTS, a file and the buttons under a message after it. `shown` is filled as they
    /// arrive. One refused after the first, or the file: no more of it goes, `refused` takes the buttons back and a last
    /// message says to answer in Atrium.
    async fn write_request(&self, series: &Series, draft: &Draft, shown: &ShownRef, refused: impl FnOnce()) -> Result<(), Failed> {
        let title = draft.text.split('\n').next().unwrap_or_default();
        let parts = parts_of(&draft.text);
        let whole = async {
            if parts.is_empty() {
                let file = self.text_file(series, "request.txt", &draft.text).await?;
                self.arrived(&series.bot_id, shown, &file, "");
                self.request_message(series, shown, &format!("{title}\n\n{}", st().messengers.in_file_above), &draft.buttons).await?;
            } else {
                for (index, part) in parts.iter().enumerate() {
                    let buttons = if index + 1 == parts.len() { draft.buttons.as_slice() } else { &[] };
                    self.request_message(series, shown, part, buttons).await?;
                }
            }
            Ok(())
        };
        match whole.await {
            // the first message refused, nothing is shown: as any message, it is sent again later
            Err(Failed::Telegram(error)) if !parts.is_empty() && shown.borrow().ids.is_empty() => return Err(error.into()),
            Err(Failed::Telegram(error)) => {
                self.host.log("messengers: cannot send a whole request", Some(&error.description));
                // no button approves what was not received whole
                refused();
                self.request_message(series, shown, &format!("{title}\n\n{}", st().messengers.not_whole), &[]).await?;
            }
            ended => ended?,
        }
        let mut shown = shown.borrow_mut();
        shown.message_id = shown.ids.last().copied().unwrap_or_default();
        Ok(())
    }

    /// [`Self::write_request`] in its turn: an error when nothing was shown, false when the series ended.
    pub(super) async fn send_request(&self, bot_id: &str, draft: &Draft, shown: &ShownRef, refused: impl FnOnce()) -> Result<bool, TelegramError> {
        let series = self.series(bot_id).await;
        match self.write_request(&series, draft, shown, refused).await {
            Ok(()) => Ok(true),
            Err(Failed::Ended) => Ok(false),
            Err(Failed::Telegram(error)) => Err(error),
        }
    }

    /// A wait's request sent and kept under `key`, so that it is sent once; forgotten when nothing was shown, to be sent
    /// again. `choice`: the id its buttons carry.
    pub(in crate::messengers::bots) fn deliver(
        self: &Rc<Self>,
        bot_id: &str,
        key: &str,
        choice: &str,
        draft: Draft,
        received_by: Received,
    ) -> impl Future<Output = Result<(), TelegramError>> + use<> {
        let (arriving, arrived) = watch::channel(());
        let shown = Shown { chat_id: self.chat_of(bot_id).unwrap_or_default(), raw: draft.raw, received: Some(received_by), arriving: Some(arrived), ..Shown::default() };
        let shown = Rc::new(RefCell::new(shown));
        // kept before sending: the next tick does not send it twice while this one waits for Telegram
        self.state.borrow_mut().sent.insert(key.to_owned(), shown.clone());
        let (this, bot_id, key, choice) = (self.clone(), bot_id.to_owned(), key.to_owned(), choice.to_owned());
        async move {
            let sending = this.send_request(&bot_id, &draft, &shown, || {
                this.state.borrow_mut().choices.remove(&choice);
            });
            let result = sending.await;
            if !matches!(result, Ok(true)) {
                let mut state = this.state.borrow_mut();
                // settled meanwhile: all of it is forgotten already
                if state.sent.get(&key).is_some_and(|each| Rc::ptr_eq(each, &shown)) {
                    state.sent.remove(&key);
                    state.key_waits.remove(&key);
                    state.choices.remove(&choice);
                }
            }
            drop(arriving);
            result.map(drop)
        }
    }

    /// What a session waits for, sent to a chat under `key` (`bot|session|request`).
    #[allow(dead_code)] // called by what tells the bots the news
    pub(in crate::messengers::bots) async fn send_wait(self: &Rc<Self>, bot_id: &str, session: &SessionInfo, wait: &PermissionPrompt, key: &str) -> Result<(), TelegramError> {
        let choice = choice_id();
        let whole = self.host.whole_request(&session.id, &wait.request_id);
        let draft = wait_message(session, wait, &choice, whole.as_ref(), 0);
        {
            let mut state = self.state.borrow_mut();
            if !draft.buttons.is_empty() {
                let offered = draft.raw.then(|| draft.buttons.iter().flatten().map(|button| button.callback_data.clone()).collect());
                let kept = Choice {
                    bot_id: bot_id.to_owned(),
                    session_id: session.id.clone(),
                    request_id: wait.request_id.clone(),
                    questions: wait.questions.clone(),
                    answers: Default::default(),
                    picked: Vec::new(),
                    offered,
                };
                state.choices.insert(choice.clone(), Rc::new(RefCell::new(kept)));
            }
            if let Some(names) = wait.secrets.as_ref().filter(|names| !names.is_empty()) {
                state.key_waits.insert(key.to_owned(), KeyWait { session_id: session.id.clone(), request_id: wait.request_id.clone(), names: names.clone() });
            }
        }
        // a reply to a request for keys is never routed to the session
        let received = if wait.secrets.as_ref().is_some_and(|names| !names.is_empty()) { Received::Keys(key.to_owned()) } else { Received::Session(session.id.clone()) };
        self.deliver(bot_id, key, &choice, draft, received).await
    }

    /// The buttons of a wait taken off, and how it was answered added.
    pub(in crate::messengers::bots) async fn settle(self: &Rc<Self>, bot_id: &str, key: &str, outcome: &str) {
        let shown = {
            let mut state = self.state.borrow_mut();
            let shown = state.sent.remove(key);
            state.key_waits.remove(key);
            state.choices.retain(|_, choice| {
                let choice = choice.borrow();
                format!("{}|{}|{}", choice.bot_id, choice.session_id, choice.request_id) != key
            });
            shown
        };
        let Some(shown) = shown else { return };
        // still on its way: closed once it is all there
        let arriving = shown.borrow().arriving.clone();
        if let Some(mut arriving) = arriving {
            while arriving.changed().await.is_ok() {}
        }
        if shown.borrow().message_id != 0 {
            self.close(bot_id, &shown, outcome).await;
        }
    }

    /// A request closed: its buttons off and `outcome` said, on its last message while it fits there, else in a reply to it.
    pub(in crate::messengers::bots) async fn close(self: &Rc<Self>, bot_id: &str, shown: &ShownRef, outcome: &str) {
        let (chat, message, said, raw) = {
            let shown = shown.borrow();
            (shown.chat_id, shown.message_id, format!("{}\n\n{outcome}", shown.text), shown.raw)
        };
        let failed = |result: Result<Value, TelegramError>| {
            if let Err(error) = result {
                self.host.log("messengers: cannot update a request", Some(&error.description));
            }
        };
        if text::len(&said) <= telegram::MAX_TEXT {
            let mut body = message_body(&said, raw);
            body["chat_id"] = json!(chat);
            body["message_id"] = json!(message);
            failed(self.api(bot_id, "editMessageText", &body).await);
            return;
        }
        let body = json!({ "chat_id": chat, "message_id": message, "reply_markup": { "inline_keyboard": [] } });
        failed(self.api(bot_id, "editMessageReplyMarkup", &body).await);
        // in its turn and not waited for: a button is never kept waiting behind another series
        if self.chat_of(bot_id) == Some(chat) {
            let (this, bot_id, outcome, shown) = (self.clone(), bot_id.to_owned(), outcome.to_owned(), shown.clone());
            spawn_local(async move {
                for under in this.say(&bot_id, &outcome, Some(message)).await {
                    this.received(&bot_id, &shown, under.message_id);
                }
            });
        }
    }
}
