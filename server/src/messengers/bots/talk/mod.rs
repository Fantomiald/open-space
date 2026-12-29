//! Links, commands, messages in.

pub mod agent;
mod send;
mod words;

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;

use crate::base::{random, random_hex};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::future::LocalBoxFuture;
use jiff::Timestamp;
use serde_json::{Value, json};
use shared::{
    accounts::messengers::{MAX_MESSENGERS, messenger_name},
    lists::session_names::display_name,
    types::{FollowMode, Messenger, MessengerInput, MessengerKind, MessengerProblem, RemoteState, Secret, SecretEntry, SessionInfo, SessionState, Trigger, TriggerRunOutcome},
};
use tokio::{sync::oneshot, task::spawn_local, time::sleep};

pub use words::{COMMANDS, Draft, MAX_LABEL, NAMED_COMMANDS, in_app, match_by_name, mentions, question_keyboard, question_text, typed, wait_message};

pub(super) use self::send::{Failed, Reach};
use self::words::is_bot_command;
use super::{Apps, Awaited, BotsHost, Capped, Choice, GoAsk, Messengers, Scripted, Shown, ShownRef, State, Stored, Turns, pressed_under};
use crate::{
    base::{
        date, json,
        stored_file::{read_stored_json, write_whole},
        text,
    },
    i18n::st,
    messengers::{
        chat::{Body, Button, ChatFile, ChatMessage, Ears, Filled, Id, Identity, Outgoing, Press},
        telegram::{parse_command, voice::VoiceError},
    },
};

/// How often the sessions are looked at.
const TICK: Duration = Duration::from_secs(2);
/// The agent's conversation left longer than this is not resumed.
const IDLE_RESET_MS: f64 = 2.0 * 60.0 * 60.0 * 1000.0;
/// How long a link code holds: past it, a new one is shown in the page.
const LINK_CODE_MS: f64 = 15.0 * 60.0 * 1000.0;
/// Wrong codes sent to a bot not linked yet before its code is replaced.
const MAX_LINK_TRIES: usize = 5;
const MAX_CONTEXT_FOLDERS: usize = 80;
const MAX_QUOTE: i64 = 1500;

/// Whether a chat follows a session, and what of it: its ends when `done`; muted, not its files.
pub(super) struct Follow {
    pub done: bool,
    pub muted: bool,
}

/// What the keys given end with: its wait settled with this outcome, or this said in the chat.
pub(super) enum KeysOutcome {
    Settle(String),
    Say(String),
}

fn random_word<const N: usize>() -> String {
    URL_SAFE_NO_PAD.encode(random::<N>())
}

/// The id a button carries.
fn choice_id() -> String {
    random_word::<9>()
}

fn take_turn(turns: &mut Turns, bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    turns.entry(bot_id.to_owned()).or_default().clone()
}

/// A code linking a chat: 192 random bits, in the characters a t.me/<bot>?start= link carries.
fn new_link_code(bot: &mut Stored, now: f64, tries: &mut HashMap<String, usize>) {
    bot.link_code = Some(Secret::from(random_word::<24>()));
    bot.link_code_at = Some(now);
    tries.remove(&bot.id);
}

fn link_code_fresh(bot: &Stored, now: f64) -> bool {
    bot.link_code.is_some() && bot.link_code_at.is_some_and(|at| now - at < LINK_CODE_MS)
}

fn folder_name(folder: &str) -> String {
    Path::new(folder).file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// With Remote Control on, the user already follows in the Claude app a session it started or answered.
fn remote_on(session: &SessionInfo) -> bool {
    session.remote.as_ref().map_or_else(|| session.remote_session.as_deref().is_some_and(|id| !id.is_empty()), |remote| remote.state != RemoteState::Failed)
}

fn name_of(session: &SessionInfo) -> &str {
    display_name(&session.name, session.title.as_deref())
}

/// A link code sent alone, as [`new_link_code`] makes them: Discord and Slack have no `/start`.
fn is_link_code(said: &str) -> bool {
    said.len() == 32 && said.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// A bot, for what comes from its app.
struct Hearing {
    bots: Rc<Messengers>,
    bot_id: String,
}

impl Ears for Hearing {
    fn identity(&self, identity: Identity) {
        self.bots.identify(&self.bot_id, identity);
    }

    fn problem(&self, problem: Option<MessengerProblem>) {
        if problem.is_some() || self.bots.state.borrow().problems.get(&self.bot_id) != Some(&MessengerProblem::Chat) {
            self.bots.set_problem(&self.bot_id, problem);
        }
    }

    /// Handled after the bot's earlier ones, without holding up what reads the bot: a voice message being transcribed or
    /// a file being downloaded never keeps a button from being answered.
    fn message(&self, message: ChatMessage) {
        let turn = take_turn(&mut self.bots.state.borrow_mut().inbox, &self.bot_id);
        let (bots, bot_id) = (self.bots.clone(), self.bot_id.clone());
        spawn_local(async move {
            let _turn = turn.lock_owned().await;
            bots.handle(&bot_id, message).await;
        });
    }

    fn press(&self, press: Press) -> LocalBoxFuture<'static, ()> {
        let (bots, bot_id) = (self.bots.clone(), self.bot_id.clone());
        let answering = spawn_local(async move { bots.on_button(&bot_id, press).await });
        Box::pin(async move { answering.await.unwrap_or_default() })
    }

    fn form(&self, filled: Filled) -> LocalBoxFuture<'static, ()> {
        let (bots, bot_id) = (self.bots.clone(), self.bot_id.clone());
        let answering = spawn_local(async move { bots.on_form(&bot_id, filled).await });
        Box::pin(async move { answering.await.unwrap_or_default() })
    }

    fn chat(&self) -> Option<Id> {
        self.bots.chat_of(&self.bot_id)
    }

    fn log(&self, message: &str, error: Option<&str>) {
        self.bots.host.log(message, error);
    }
}

impl State {
    fn bot(&mut self, id: &str) -> Option<&mut Stored> {
        self.bots.iter_mut().find(|bot| bot.id == id)
    }
}

impl Messengers {
    /// The bots of `file`.
    pub fn new(host: Rc<dyn BotsHost>, file: PathBuf, apps: Apps) -> Rc<Self> {
        let raw = read_stored_json(&file, Value::is_array, |message| host.log(&format!("messengers: {message}"), None));
        let grouped = |bot: &Value| bot["chatId"].as_i64().is_some_and(|id| id < 0);
        if raw.as_ref().and_then(Value::as_array).is_some_and(|bots| bots.iter().any(grouped)) {
            host.log("messengers: a group chat was unlinked, only a private chat can be linked", None);
        }
        let bots = match raw {
            Some(Value::Array(bots)) => bots.into_iter().filter_map(Stored::read).take(MAX_MESSENGERS).collect(),
            _ => Vec::new(),
        };
        let state = State { bots, since: host.now(), goes: Capped::default(), ..State::default() };
        Rc::new(Self { host, file, apps, state: RefCell::new(state) })
    }

    /// The bots as the page sees them.
    pub fn list(&self) -> Vec<Messenger> {
        let state = self.state.borrow();
        let shown = |bot: &Stored| Messenger {
            id: bot.id.clone(),
            kind: bot.kind.clone(),
            name: bot.name.clone(),
            username: bot.username.clone(),
            install: state.identities.get(&bot.id).and_then(|identity| identity.install.clone()),
            chat: state.identities.get(&bot.id).and_then(|identity| identity.chat.clone()),
            linked: bot.chat_id.is_some(),
            link_code: bot.link_code.clone().filter(|_| bot.chat_id.is_none()),
            all_sessions: bot.all_sessions,
            mark_relayed: bot.mark_relayed == Some(true),
            model: bot.model.clone(),
            problem: state.problems.get(&bot.id).cloned(),
        };
        state.bots.iter().map(shown).collect()
    }

    pub fn has(&self, id: &str) -> bool {
        self.state.borrow().bots.iter().any(|bot| bot.id == id)
    }

    /// The bots' keys, for nothing but masking them in Settings > Logs.
    pub fn tokens(&self) -> Vec<Secret> {
        self.state.borrow().bots.iter().flat_map(|bot| [Some(bot.token.clone()), bot.app_token.clone()]).flatten().collect()
    }

    pub fn start(self: &Rc<Self>) {
        let ids: Vec<String> = {
            let mut state = self.state.borrow_mut();
            state.stopped = false;
            state.bots.iter().map(|bot| bot.id.clone()).collect()
        };
        for id in ids {
            self.listen(&id);
        }
        if self.state.borrow().timer.is_some() {
            return;
        }
        let (stop, mut stopped) = oneshot::channel();
        self.state.borrow_mut().timer = Some(stop);
        let this = self.clone();
        spawn_local(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = &mut stopped => return,
                    () = sleep(TICK) => {}
                }
                let this = this.clone();
                spawn_local(async move { this.tick().await });
            }
        });
    }

    pub fn stop(&self) {
        let mut state = self.state.borrow_mut();
        state.stopped = true;
        state.timer = None;
        state.polling.clear();
    }

    /// Looks at the sessions once, and tells each linked bot what changed.
    pub async fn tick(self: &Rc<Self>) {
        self.renew_link_codes();
        {
            let mut state = self.state.borrow_mut();
            if state.ticking || !state.bots.iter().any(|bot| bot.chat_id.is_some()) {
                return;
            }
            state.ticking = true;
        }
        self.tell_bots().await;
        self.state.borrow_mut().ticking = false;
    }

    /// Adds a bot (no `id`) or changes one; false when there are too many, or the bot is unknown.
    pub fn save(self: &Rc<Self>, id: Option<&str>, input: MessengerInput) -> bool {
        let now = self.host.now();
        let kind = input.kind.unwrap_or(MessengerKind::Telegram);
        let (id, reconnect) = {
            let mut state = self.state.borrow_mut();
            let State { bots, link_tries, problems, identities, .. } = &mut *state;
            let at = match id {
                Some(id) => match bots.iter().position(|bot| bot.id == id) {
                    Some(at) => Some(at),
                    None => return false,
                },
                None => None,
            };
            let token = input.token.filter(|token| !token.expose().is_empty());
            let app_token = input.app_token.filter(|token| !token.expose().is_empty());
            let (at, another) = match (at, token) {
                // the keys of one app are no use to a bot of another
                (Some(at), Some(_)) if bots[at].kind != kind => return false,
                (Some(at), token) => {
                    let bot = &mut bots[at];
                    let another = token.is_some_and(|token| {
                        let changed = token.expose() != bot.token.expose();
                        bot.token = token;
                        changed
                    });
                    (at, another)
                }
                (None, Some(token)) if bots.len() < MAX_MESSENGERS => {
                    let id: String = random_hex(8);
                    let mut fields = serde_json::Map::new();
                    fields.insert("id".to_owned(), json!(id));
                    fields.insert("kind".to_owned(), json!(kind));
                    fields.insert("token".to_owned(), json!(token.expose()));
                    let Some(bot) = Stored::read(Value::Object(fields)) else { return false };
                    bots.push(bot);
                    (bots.len() - 1, true)
                }
                (None, _) => return false,
            };
            let bot = &mut bots[at];
            bot.name = input.name;
            bot.all_sessions = input.all_sessions;
            bot.mark_relayed = Some(input.mark_relayed == Some(true));
            bot.model = input.model;
            let another_app_token = app_token.is_some_and(|token| {
                let changed = bot.app_token.as_ref().map(Secret::expose) != Some(token.expose());
                bot.app_token = Some(token);
                changed
            });
            // a new token is another bot: its chat is linked again
            if another {
                bot.chat_id = None;
                bot.username = None;
                bot.conversation = None;
                bot.key_requests = None;
                new_link_code(bot, now, link_tries);
            }
            let reconnect = another || another_app_token;
            if reconnect {
                problems.remove(&bot.id);
                identities.remove(&bot.id);
            }
            (bot.id.clone(), reconnect)
        };
        self.write();
        if reconnect {
            self.listen(&id);
        }
        self.host.on_change();
        true
    }

    pub fn remove(&self, id: &str) {
        if !self.has(id) {
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.polling.remove(id);
            state.problems.remove(id);
            state.identities.remove(id);
            state.bots.retain(|bot| bot.id != id);
            let other = format!("{id}|");
            state.sent.retain(|key, _| !key.starts_with(&other));
            state.key_waits.retain(|key, _| !key.starts_with(&other));
            state.key_messages.retain(|key| !key.starts_with(&other));
        }
        self.write();
        self.host.on_change();
    }

    /// A message to check the bot reaches the phone.
    pub async fn test(&self, id: &str) {
        self.say(id, st().messengers.test, None).await;
    }

    /// Forgets the linked chat: a new code links another one (another phone, another account).
    pub fn relink(&self, id: &str) {
        let now = self.host.now();
        {
            let mut state = self.state.borrow_mut();
            let State { bots, link_tries, problems, .. } = &mut *state;
            let Some(bot) = bots.iter_mut().find(|bot| bot.id == id) else { return };
            bot.chat_id = None;
            new_link_code(bot, now, link_tries);
            bot.conversation = None;
            if problems.get(id) == Some(&MessengerProblem::Chat) {
                problems.remove(id);
            }
        }
        self.write();
        self.host.on_change();
    }

    /// The codes past LINK_CODE_MS (or from a file of before) replaced, so that the page shows one that links.
    fn renew_link_codes(&self) {
        let now = self.host.now();
        let mut renewed = false;
        {
            let mut state = self.state.borrow_mut();
            let State { bots, link_tries, .. } = &mut *state;
            for bot in bots.iter_mut().filter(|bot| bot.chat_id.is_none() && !link_code_fresh(bot, now)) {
                new_link_code(bot, now, link_tries);
                renewed = true;
            }
        }
        if renewed {
            self.write();
            self.host.on_change();
        }
    }

    /// `/start <code>` from a chat while the bot is not linked, or the code alone in Discord and Slack: the one shown in the
    /// page, still fresh, links that chat.
    /// Anything else counts as a wrong try, and the code is replaced after MAX_LINK_TRIES of them or once stale; the chat is
    /// told nothing either way.
    async fn try_link(&self, bot_id: &str, code: &str, chat: Id) {
        let now = self.host.now();
        let linked = {
            let mut state = self.state.borrow_mut();
            let State { bots, link_tries, .. } = &mut *state;
            let Some(bot) = bots.iter_mut().find(|bot| bot.id == bot_id) else { return };
            if link_code_fresh(bot, now) && bot.link_code.as_ref().is_some_and(|kept| kept.expose() == code) {
                bot.chat_id = Some(chat);
                bot.link_code = None;
                bot.link_code_at = None;
                link_tries.remove(bot_id);
                Some(bot.name.clone())
            } else {
                let tries = link_tries.entry(bot_id.to_owned()).or_default();
                *tries += 1;
                if *tries < MAX_LINK_TRIES && link_code_fresh(bot, now) {
                    return;
                }
                new_link_code(bot, now, link_tries);
                None
            }
        };
        self.write();
        self.host.on_change();
        if let Some(name) = linked {
            self.say(bot_id, &self.typed(bot_id, &(st().messengers.linked)(&name)), None).await;
        }
    }

    /// `/start` from a group or a channel while the bot is not linked: it is told that only a private chat is, and a code
    /// its members could read there is replaced.
    fn refuse_link(self: &Rc<Self>, bot_id: &str, code: &str, chat: Id) {
        let now = self.host.now();
        let seen = {
            let mut state = self.state.borrow_mut();
            let State { bots, link_tries, .. } = &mut *state;
            let bot = bots.iter_mut().find(|bot| bot.id == bot_id && bot.link_code.as_ref().is_some_and(|kept| kept.expose() == code));
            bot.map(|bot| new_link_code(bot, now, link_tries)).is_some()
        };
        if seen {
            self.write();
            self.host.on_change();
        }
        // not waited for: a group the bot may not write to never holds up the user's own link
        let (this, bot_id) = (self.clone(), bot_id.to_owned());
        spawn_local(async move {
            let Ok(Reach { app, account }) = this.reach(&bot_id) else { return };
            let said = Outgoing { body: Body::new(st().messengers.private_only), buttons: &[], reply_to: None };
            if let Err(error) = app.send(&account, &chat, said).await {
                this.host.log("messengers: cannot send", Some(&error.description));
            }
        });
    }

    /// Its agent's model from its next message on (set_model): a turn under way keeps its conversation.
    pub fn set_model(&self, bot_id: &str, model: &str) {
        {
            let mut state = self.state.borrow_mut();
            let Some(bot) = state.bot(bot_id).filter(|bot| bot.model != model) else { return };
            model.clone_into(&mut bot.model);
        }
        self.write();
        self.host.on_change();
    }

    pub fn set_follow(&self, bot_id: &str, session_id: &str, mode: FollowMode) {
        let key = format!("{bot_id}|{session_id}");
        let mut state = self.state.borrow_mut();
        if mode == FollowMode::Unfollow {
            state.awaited.remove(&key);
        }
        state.forced.insert(key, mode);
    }

    /// Whether the bot follows the session, and how.
    pub(super) fn follows(&self, bot_id: &str, session: &SessionInfo, triggers: &[Trigger]) -> Option<Follow> {
        let key = format!("{bot_id}|{}", session.id);
        let state = self.state.borrow();
        let followed = |done| Some(Follow { done, muted: false });
        match state.forced.get(&key) {
            Some(FollowMode::Unfollow) => return None,
            Some(FollowMode::Mute) => return Some(Follow { done: false, muted: true }),
            Some(FollowMode::Follow) => return followed(true),
            _ => {}
        }
        if state.bots.iter().any(|bot| bot.id == bot_id && bot.all_sessions) {
            return followed(true);
        }
        // one it started, or wrote to from the chat: its end is told, whatever its trigger's notifyDone says
        if (state.started.contains(&key) || state.replied.contains(&key)) && !remote_on(session) {
            return followed(true);
        }
        let trigger = session.trigger.as_ref().and_then(|tag| triggers.iter().find(|each| each.id == tag.id));
        match trigger.filter(|trigger| trigger.input.messengers.iter().any(|id| id == bot_id)) {
            Some(trigger) => followed(trigger.input.notify_done),
            None => state.awaited.contains_key(&key).then_some(Follow { done: false, muted: false }),
        }
    }

    /// Whether the bot is told what a pipeline's session waits for, though it does not follow it: nobody else would be,
    /// and it would wait unheard. Nothing else of the session is told. Not one /unfollow dropped, nor one it started,
    /// wrote to or answered with Remote Control on.
    pub(super) fn hears_waits(&self, bot_id: &str, session: &SessionInfo) -> bool {
        let key = format!("{bot_id}|{}", session.id);
        let state = self.state.borrow();
        let reached = [&state.started, &state.replied, &state.answered_unfollowed].iter().any(|keys| keys.contains(&key));
        session.team.is_some() && state.forced.get(&key) != Some(&FollowMode::Unfollow) && !(reached && remote_on(session))
    }

    /// A session's text leads with its name and a reply to it goes back to that session; with no session (the external
    /// program) the text is plain and nothing is remembered, so no reply reaches a session.
    pub async fn notify(&self, bot_id: &str, session_id: Option<&str>, said: &str) -> Result<(), String> {
        if self.chat_of(bot_id).is_none() {
            return Err(st().messengers.not_linked.to_owned());
        }
        let session = session_id.and_then(|id| self.host.sessions().into_iter().find(|each| each.id == id));
        if session_id.is_some() && session.is_none() {
            return Err(st().messengers.session_gone.to_owned());
        }
        let said = session.as_ref().map_or_else(|| said.to_owned(), |session| format!("{} : {said}", name_of(session)));
        let sent = self.say(bot_id, &said, None).await;
        if sent.is_empty() {
            return Err(in_app(st().messengers.not_sent, &self.kind_of(bot_id)));
        }
        if let Some(session) = session {
            for message in sent {
                self.remember(bot_id, message.id.as_ref(), &session.id);
            }
        }
        Ok(())
    }

    pub(super) fn linked_bots(&self) -> Vec<(String, Id)> {
        self.state.borrow().bots.iter().filter_map(|bot| Some((bot.id.clone(), bot.chat_id.clone()?))).collect()
    }

    pub async fn broadcast(&self, said: &str, session_id: Option<&str>) {
        let failed = session_id.and_then(|id| self.host.sessions().into_iter().find(|each| each.id == id && each.state == SessionState::Error));
        let triggers = self.host.triggers();
        for (bot_id, _) in self.linked_bots() {
            if failed.as_ref().is_some_and(|session| self.follows(&bot_id, session, &triggers).is_some()) {
                continue;
            }
            for message in self.say(&bot_id, said, None).await {
                if let Some(session) = session_id {
                    self.remember(&bot_id, message.id.as_ref(), session);
                }
            }
        }
    }

    /// Asks every linked chat for a pipeline member's go: Go and No buttons, and the words replied to the ask go with the
    /// answer.
    pub async fn ask_go(&self, run_id: &str, member_id: &str, said: &str) {
        let words = &st().messengers.go;
        for (bot_id, chat) in self.linked_bots() {
            let id = choice_id();
            let button = |text: &str, answer: &str| Button { text: text.to_owned(), callback_data: format!("g:{id}:{answer}") };
            let draft = Draft { text: format!("{said}\n\n{}", words.or_reply), buttons: vec![vec![button(words.yes, "go"), button(words.no, "no")]], raw: false };
            let shown = Rc::new(RefCell::new(Shown { chat_id: Some(chat), ..Shown::default() }));
            // kept before sending: words replied to its first messages are taken while the others are on their way
            let ask = GoAsk { bot_id: bot_id.clone(), run_id: run_id.to_owned(), member_id: member_id.to_owned(), words: String::new(), shown: shown.clone() };
            self.state.borrow_mut().goes.set(id.clone(), ask);
            let forget = || {
                self.state.borrow_mut().goes.remove(&id);
            };
            match self.send_request(&bot_id, &draft, &shown, forget).await {
                Ok(true) => {}
                Ok(false) => forget(),
                Err(error) => {
                    forget();
                    self.host.log("messengers: cannot ask for a go", Some(&error.description));
                }
            }
        }
    }

    /// The id of the go asked in a chat by one of its messages.
    fn go_at(&self, bot_id: &str, message_id: &Id) -> Option<String> {
        let state = self.state.borrow();
        state.goes.0.iter().find(|(_, ask)| ask.bot_id == bot_id && ask.shown.borrow().ids.contains(message_id)).map(|(id, _)| id.clone())
    }

    /// Gives the go (or the no) a button stands for, with the words replied before; what the button's toast says.
    pub(super) async fn answer_go(self: &Rc<Self>, bot_id: &str, button: &Press, id: &str, go: bool) -> Option<&'static str> {
        let expired = st().messengers.expired;
        let chat = self.chat_of(bot_id);
        let ask = {
            let mut state = self.state.borrow_mut();
            let pressed = |ask: &GoAsk| ask.bot_id == bot_id && pressed_under(button, chat.as_ref(), ask.shown.borrow().message_id.as_ref());
            if !state.goes.get(id).is_some_and(pressed) {
                return Some(expired);
            }
            state.goes.remove(id)?
        };
        let given = self.host.team_go(ask.run_id.clone(), ask.member_id.clone(), go, ask.words.clone()).await;
        let taken = given.unwrap_or_else(|error| {
            self.host.log("messengers: cannot give the go", Some(&error));
            false
        });
        let words = &st().messengers.go;
        let app = messenger_name(&self.kind_of(bot_id));
        let outcome = match (taken, go) {
            (false, _) => expired.to_owned(),
            (true, true) => (words.given)(&ask.words, app),
            (true, false) => (words.refused)(&ask.words, app),
        };
        self.close(bot_id, &ask.shown, &outcome).await;
        (!taken).then_some(expired)
    }

    /// Sends a file to a bot's chat (its agent's send_file).
    pub async fn send_file(&self, bot_id: &str, file: &Path, caption: &str) -> Result<(), String> {
        if self.chat_of(bot_id).is_none() {
            return Err(st().messengers.not_linked.to_owned());
        }
        let series = self.series(bot_id).await;
        match self.captioned(&series, file, caption, &mut Vec::new()).await {
            Err(Failed::Refused(error)) => Err(error.description),
            _ => Ok(()),
        }
    }

    fn write(&self) {
        let bots: Vec<Value> = self.state.borrow().bots.iter().map(Stored::write).collect();
        if let Err(error) = write_whole(&self.file, &format!("{}\n", json::stringify_pretty(&Value::Array(bots)))) {
            self.host.log("messengers: cannot save", Some(&error.to_string()));
        }
    }

    pub(super) fn set_problem(&self, bot_id: &str, problem: Option<MessengerProblem>) {
        {
            let mut state = self.state.borrow_mut();
            if state.problems.get(bot_id) == problem.as_ref() {
                return;
            }
            match problem {
                Some(problem) => state.problems.insert(bot_id.to_owned(), problem),
                None => state.problems.remove(bot_id),
            };
        }
        self.host.on_change();
    }

    /// What its app says of the bot.
    fn identify(&self, bot_id: &str, identity: Identity) {
        let (renamed, moved) = {
            let mut state = self.state.borrow_mut();
            let Some(bot) = state.bot(bot_id) else { return };
            let renamed = bot.username.as_deref() != Some(identity.username.as_str());
            bot.username = Some(identity.username.clone());
            let before = state.identities.insert(bot_id.to_owned(), identity.clone()).unwrap_or_default();
            (renamed, (before.install, before.chat) != (identity.install, identity.chat))
        };
        if renamed {
            self.write();
        }
        if renamed || moved {
            self.host.on_change();
        }
    }

    /// Reads the bot's messages for as long as it is kept.
    fn listen(self: &Rc<Self>, bot_id: &str) {
        let Ok(Reach { app, account }) = self.reach(bot_id) else { return };
        let (stop, mut stopped) = oneshot::channel::<()>();
        // the one before ends as its sender is dropped
        self.state.borrow_mut().polling.insert(bot_id.to_owned(), stop);
        let ears = Hearing { bots: self.clone(), bot_id: bot_id.to_owned() };
        spawn_local(async move {
            tokio::select! {
                biased;
                _ = &mut stopped => {}
                () = app.listen(account, &ears) => {}
            }
        });
    }

    /// A text of ours with the commands as the bot's app has them typed.
    fn typed(&self, bot_id: &str, said: &str) -> String {
        self.reach(bot_id).map_or_else(|_| said.to_owned(), |reach| typed(said, reach.app.limits().command))
    }

    async fn handle(self: &Rc<Self>, bot_id: &str, message: ChatMessage) {
        // what goes with a file is no command
        let command = if message.files.is_empty() { parse_command(&message.text) } else { None };
        let chat = self.chat_of(bot_id);
        // a private chat is linked by the code shown in Snowkite; any other chat is ignored
        if chat.is_none() {
            let code = match command {
                Some((name, code)) if name == "start" => Some(code),
                _ => Some(text::trim(&message.text).to_owned()).filter(|said| is_link_code(said) && self.kind_of(bot_id) != MessengerKind::Telegram),
            };
            match code {
                Some(code) if message.private => self.try_link(bot_id, &code, message.chat).await,
                Some(code) => self.refuse_link(bot_id, &code, message.chat),
                None => {}
            }
            return;
        }
        if chat.as_ref() != Some(&message.chat) {
            return;
        }
        let replied_to = message.reply_to.as_ref().map(|replied| &replied.id);
        let answer_to = message.answer_to.as_ref();
        // a reply to a request for keys holds their values: taken before anything reads or keeps the message (one of the
        // bot's commands stays a command; any other text, "/" first included, is values)
        let commanded = command.as_ref().is_some_and(|(name, _)| is_bot_command(name));
        if let Some(request) = replied_to.filter(|_| !commanded)
            && let Some(wait) = self.key_request_at(bot_id, request)
        {
            return self.take_keys(bot_id, &message, request, &wait).await;
        }
        let heard = match message.files.iter().find(|file| file.voice) {
            Some(voice) => match self.hear(bot_id, &voice.source, answer_to).await {
                Some(heard) => Some(heard),
                None => return,
            },
            None => None,
        };
        let files = if heard.is_none() { self.files_of(bot_id, &message.files).await } else { Vec::new() };
        let session_id = replied_to.and_then(|to| self.state.borrow().about.get(&format!("{bot_id}|{to}")).cloned());
        let said = heard.unwrap_or_else(|| text::trim(&message.text).to_owned());
        if let Some(to) = replied_to.filter(|_| command.is_none() && !said.is_empty()) {
            if let Some(go) = self.go_at(bot_id, to) {
                if let Some(ask) = self.state.borrow_mut().goes.0.iter_mut().find(|(id, _)| *id == go) {
                    ask.1.words = said;
                }
                self.say(bot_id, st().messengers.go.noted, answer_to).await;
                return;
            }
            if self.answer_reply(bot_id, to, &said).await {
                return;
            }
        }
        if let Some(session_id) = session_id.filter(|_| command.is_none()) {
            return self.pass(bot_id, &session_id, &said, files, answer_to).await;
        }
        if let Some((name, rest)) = command {
            return self.on_command(bot_id, &name, &rest, answer_to).await;
        }
        if said.is_empty() && files.is_empty() {
            return;
        }
        let turn = take_turn(&mut self.state.borrow_mut().asking, bot_id);
        let (this, bot_id) = (self.clone(), bot_id.to_owned());
        spawn_local(async move {
            let _turn = turn.lock_owned().await;
            this.ask(&bot_id, &said, &files, &message).await;
        });
    }

    /// The words replied to a message of a question, as its answer: false when that is no question still asked.
    async fn answer_reply(self: &Rc<Self>, bot_id: &str, message_id: &Id, said: &str) -> bool {
        let Some((number, choice, shown)) = self.question_at(bot_id, message_id) else { return false };
        // what becomes of its message depends on all of it being there
        let arriving = shown.borrow().arriving.clone();
        if let Some(mut arriving) = arriving {
            while arriving.changed().await.is_ok() {}
        }
        // gone when the app did not take the whole question: the words go to its session
        if !self.state.borrow().choices.get(&number).is_some_and(|kept| Rc::ptr_eq(kept, &choice)) {
            return false;
        }
        if let Err(error) = self.answer_question(bot_id, &number, choice, said.to_owned()).await {
            self.host.log("messengers: cannot handle a message", Some(&error));
        }
        true
    }

    /// The question a message of the bot asks, while it waits.
    fn question_at(&self, bot_id: &str, message_id: &Id) -> Option<(String, Rc<RefCell<Choice>>, ShownRef)> {
        let state = self.state.borrow();
        state.choices.iter().find_map(|(number, kept)| {
            let choice = kept.borrow();
            let shown = state.sent.get(&format!("{bot_id}|{}|{}", choice.session_id, choice.request_id))?;
            let asks = choice.bot_id == bot_id && choice.questions.is_some() && shown.borrow().ids.contains(message_id);
            asks.then(|| (number.clone(), kept.clone(), shown.clone()))
        })
    }

    /// A reply to a message about a session, passed to it.
    async fn pass(&self, bot_id: &str, session_id: &str, said: &str, files: Vec<String>, answer_to: Option<&Id>) {
        let Some(session) = self.host.sessions().into_iter().find(|each| each.id == session_id) else {
            self.say(bot_id, st().messengers.session_gone, None).await;
            return;
        };
        self.await_reply(bot_id, &session.id);
        if let Err(error) = self.host.send(&session.id, said, files) {
            self.say(bot_id, &error, answer_to).await;
            return;
        }
        self.state.borrow_mut().replied.insert(format!("{bot_id}|{}", session.id));
        self.say(bot_id, &(st().messengers.passed)(name_of(&session)), answer_to).await;
    }

    /// What its agent passes on: unchanged when they are the user's own words, else marked as relayed if the bot asks.
    pub fn relay(&self, bot_id: &str, words: &str) -> String {
        let flat = |value: &str| value.split(|c: char| c.is_whitespace() || c == '\u{feff}').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase();
        let said = flat(words);
        let state = self.state.borrow();
        let heard = flat(state.heard.get(bot_id).map_or("", String::as_str));
        let marked = state.bots.iter().any(|bot| bot.id == bot_id && bot.mark_relayed == Some(true));
        if !marked || (!said.is_empty() && heard.contains(&said)) { words.to_owned() } else { format!("{words}\n\n{}", st().messengers.relayed) }
    }

    /// The end of the turn that takes what was passed to the session is told to the bot.
    pub fn await_reply(&self, bot_id: &str, session_id: &str) {
        let key = format!("{bot_id}|{session_id}");
        if self.state.borrow().forced.get(&key) == Some(&FollowMode::Unfollow) {
            return;
        }
        let after = self.host.events(session_id, 0.0).last().map_or(0.0, |event| event.seq.0);
        self.state.borrow_mut().awaited.insert(key, Awaited { after, started: false });
    }

    /// Plain words to the bot's agent, the app showing meanwhile that it answers.
    async fn ask(&self, bot_id: &str, said: &str, files: &[String], message: &ChatMessage) {
        let quote = message.reply_to.as_ref().map_or("", |replied| replied.text.as_str());
        let (Some(chat), Ok(Reach { app, account })) = (self.chat_of(bot_id), self.reach(bot_id)) else { return };
        let before: Vec<String> = self.host.sessions().into_iter().map(|session| session.id).collect();
        let now = self.host.now();
        let (model, conversation) = {
            let mut state = self.state.borrow_mut();
            state.heard.insert(bot_id.to_owned(), said.to_owned());
            let Some(bot) = state.bot(bot_id) else { return };
            if bot.last_asked.is_some_and(|last| now - last > IDLE_RESET_MS) {
                bot.conversation = None;
            }
            bot.last_asked = Some(now);
            (bot.model.clone(), bot.conversation.clone())
        };
        self.write();
        let words = if files.is_empty() { said.to_owned() } else { format!("{said}\n\n{}", (st().messengers.files_sent)(files)) };
        let asked = format!("{}\n\n{words}", self.context(now, quote));
        let answering = self.host.agent(bot_id.to_owned(), model, asked, conversation);
        let (answer, conversation) = tokio::select! {
            biased;
            () = app.busy(&account, &chat, message.id.as_ref()) => return,
            answered = answering => answered,
        };
        let changed = self.state.borrow_mut().bot(bot_id).is_some_and(|bot| {
            let changed = bot.conversation != conversation;
            bot.conversation = conversation;
            changed
        });
        if changed {
            self.write();
        }
        // the sessions its agent started are followed like those of /new
        for session in self.host.sessions() {
            if !before.contains(&session.id) {
                self.state.borrow_mut().started.insert(format!("{bot_id}|{}", session.id));
            }
        }
        let answer = if answer.is_empty() { st().messengers.agent_silent } else { &answer };
        self.say(bot_id, answer, message.answer_to.as_ref()).await;
    }

    fn context(&self, now: f64, quote: &str) -> String {
        let words = &st().messengers.context;
        let zone = self.host.zone();
        let zone_name = zone.iana_name().unwrap_or("UTC").to_owned();
        let at = jiff::ZonedDateTime::new(Timestamp::from_millisecond(now as i64).unwrap_or_default(), zone);
        let clean = |value: &str| text::trim(&value.replace(['<', '>'], " ")).to_owned();
        let states = &st().messengers.states;
        let row = |session: &SessionInfo| {
            let state = states.get(session.state.as_str()).unwrap_or(session.state.as_str());
            let remote = if session.remote_session.as_deref().is_some_and(|id| !id.is_empty()) { " · RC" } else { "" };
            let trigger = session.trigger.as_ref().map_or_else(String::new, |trigger| format!(" · {}", clean(&trigger.name)));
            format!("- {} · {} · {state}{remote}{trigger}", clean(name_of(session)), clean(&session.cwd))
        };
        let none = || vec![format!("- {}", words.none)];
        let mut sessions: Vec<String> = self.host.sessions().iter().filter(|session| session.state != SessionState::Closed).map(row).collect();
        if sessions.is_empty() {
            sessions = none();
        }
        let mut folders: Vec<String> = self.host.folders().iter().take(MAX_CONTEXT_FOLDERS).map(|folder| format!("- {}", clean(folder))).collect();
        if folders.is_empty() {
            folders = none();
        }
        let mut lines = vec!["<context>".to_owned(), format!("{} : {} ({zone_name})", words.time, date::long(words.locale, &at)), format!("{} :", words.sessions)];
        lines.extend(sessions);
        lines.push(format!("{} :", words.folders));
        lines.extend(folders);
        if !text::trim(quote).is_empty() {
            lines.push(format!("{} :", words.quote));
            lines.push(text::slice(&clean(quote), 0, Some(MAX_QUOTE)));
        }
        lines.push("</context>".to_owned());
        lines.join("\n")
    }

    /// A reply to a request for keys (`wait_key`: its wait): its lines are their values, in the order asked. The message
    /// is deleted whatever happens, and its text goes nowhere but the session's key store: not to the session, the agent,
    /// the log, nor any message of the bot, which never answers the reply itself (Telegram would quote it) but the request.
    async fn take_keys(self: &Rc<Self>, bot_id: &str, message: &ChatMessage, request: &Id, wait_key: &str) {
        let (Ok(Reach { app, account }), Some(message_id)) = (self.reach(bot_id), message.id.clone()) else { return };
        if app.limits().fields.is_some() {
            self.say(bot_id, st().messengers.key_in_form, Some(request)).await;
            return;
        }
        // asked first, whatever happens next
        let deleted = {
            let (this, chat) = (self.clone(), message.chat.clone());
            spawn_local(async move {
                let deleted = app.remove(&account, &chat, &message_id).await;
                if let Err(error) = &deleted {
                    this.host.log("messengers: cannot delete a reply holding keys", Some(&error.description));
                }
                deleted.is_ok()
            })
        };
        // settled before anything is awaited: a tick meanwhile would say it was answered in Snowkite
        let lines = || message.text.split('\n').map(text::trim).filter(|line| !line.is_empty()).collect();
        match self.give_keys(bot_id, wait_key, (message.files.is_empty() && !message.text.is_empty()).then(lines)) {
            KeysOutcome::Settle(outcome) => self.settle(bot_id, wait_key, &outcome).await,
            KeysOutcome::Say(said) => {
                self.say(bot_id, &said, Some(request)).await;
            }
        }
        if !deleted.await.unwrap_or(false) {
            self.say(bot_id, st().messengers.key_not_deleted, Some(request)).await;
        }
    }

    /// Gives keys to their wait, if it still waits for them (nothing is awaited: it cannot end between the check and the
    /// giving). `values`: None when what was replied is no text.
    pub(super) fn give_keys(&self, bot_id: &str, wait_key: &str, values: Option<Vec<&str>>) -> KeysOutcome {
        let words = &st().messengers;
        let say = |said: &str| KeysOutcome::Say(said.to_owned());
        // given in Snowkite or the turn over, even when the bot has not looked again yet
        let waits = |wait: &super::KeyWait| {
            self.host.sessions().iter().any(|session| session.id == wait.session_id && session.permissions.iter().any(|each| each.request_id == wait.request_id))
        };
        let kept = self.state.borrow().key_waits.get(wait_key).cloned();
        let Some(wait) = kept.filter(waits) else { return say(words.key_gone) };
        let Some(values) = values else { return say(words.key_as_text) };
        if values.len() != wait.names.len() {
            return KeysOutcome::Say((words.key_count)(wait.names.len() as f64));
        }
        let entries: Vec<SecretEntry> =
            wait.names.iter().zip(values).map(|(name, value)| SecretEntry { name: name.clone(), value: Secret::from(value.to_owned()), scope: None }).collect();
        // nothing kept (a value too long, too many keys): said without the error, nor the values
        let kept = self.host.give_secrets(&wait.session_id, &wait.request_id, &entries).unwrap_or_default();
        if kept.is_empty() {
            return say(words.key_refused);
        }
        let refused: Vec<String> = wait.names.into_iter().filter(|name| !kept.contains(name)).collect();
        KeysOutcome::Settle((words.keys_given)(&kept, &refused, messenger_name(&self.kind_of(bot_id))))
    }

    /// What a voice message says, told back to the chat; None when it could not be heard, which is said.
    async fn hear(&self, bot_id: &str, source: &str, answer_to: Option<&Id>) -> Option<String> {
        let words = &st().messengers;
        let Reach { app, account } = self.reach(bot_id).ok()?;
        let heard = match app.download(&account, source).await {
            Ok(bytes) => self.host.transcribe(bytes, words.context.locale.to_owned()).await,
            Err(error) => Err(VoiceError::Failed(error.description)),
        };
        let (said, heard) = match heard {
            Ok(heard) if heard.is_empty() => (words.voice_empty.to_owned(), None),
            Ok(heard) => ((words.heard)(&heard), Some(heard)),
            Err(VoiceError::Unavailable(missing)) => ((words.voice_unavailable)(&missing.iter().map(|tool| (*tool).to_owned()).collect::<Vec<_>>()), None),
            Err(VoiceError::Failed(error)) => {
                self.host.log("messengers: cannot hear a voice message", Some(&error));
                (words.voice_failed.to_owned(), None)
            }
        };
        self.say(bot_id, &said, answer_to).await;
        heard
    }

    /// The files of a message, kept as uploads a session opens.
    async fn files_of(&self, bot_id: &str, files: &[ChatFile]) -> Vec<String> {
        let Ok(Reach { app, account }) = self.reach(bot_id) else { return Vec::new() };
        let mut kept = Vec::new();
        for file in files {
            match app.download(&account, &file.source).await.map_err(|error| error.description).and_then(|bytes| self.host.save_upload(&file.name, &bytes)) {
                Ok(id) => kept.push(id),
                Err(_) => {
                    self.say(bot_id, st().messengers.file_too_large, None).await;
                }
            }
        }
        kept
    }

    async fn on_command(&self, bot_id: &str, command: &str, rest: &str, answer_to: Option<&Id>) {
        let answer = self.command(bot_id, command, rest).await;
        self.say(bot_id, &answer, answer_to).await;
    }

    /// Does what a command asks; what the bot answers.
    async fn command(&self, bot_id: &str, command: &str, rest: &str) -> String {
        let words = &st().messengers;
        let sessions: Vec<SessionInfo> = self.host.sessions().into_iter().filter(|session| session.state != SessionState::Closed).collect();
        let called = |session: &SessionInfo| {
            let twice = sessions.iter().any(|other| other.id != session.id && name_of(other) == name_of(session));
            if twice { session.name.clone() } else { name_of(session).to_owned() }
        };
        let names = || sessions.iter().map(&called).collect::<Vec<_>>();
        match command {
            "sessions" => {
                if sessions.is_empty() {
                    return words.no_sessions.to_owned();
                }
                let row = |session: &SessionInfo| {
                    let state = words.states.get(session.state.as_str()).unwrap_or(session.state.as_str());
                    let trigger = session.trigger.as_ref().map_or_else(String::new, |trigger| format!(" · {}", trigger.name));
                    let remote = if session.remote_session.as_deref().is_some_and(|id| !id.is_empty()) { " · RC" } else { "" };
                    format!("{} · {state} · {}{trigger}{remote}", called(session), folder_name(&session.cwd))
                };
                sessions.iter().map(row).collect::<Vec<_>>().join("\n")
            }
            "run" => self.run_command(bot_id, rest).await,
            "new" => {
                let folders = self.host.folders();
                let found = match_by_name(&folders, |folder| folder_name(folder), rest).filter(|(_, rest)| !rest.is_empty());
                let Some((folder, task)) = found else {
                    return self.typed(bot_id, &(words.which_folder)(&folders.iter().map(|folder| folder_name(folder)).collect::<Vec<_>>()));
                };
                match self.host.start_session(folder.clone(), task).await {
                    Ok(session) => {
                        self.state.borrow_mut().started.insert(format!("{bot_id}|{}", session.id));
                        (words.session_started)(name_of(&session), &folder_name(folder))
                    }
                    Err(error) => error,
                }
            }
            "stop" | "remote" | "follow" | "unfollow" | "mute" => {
                let Some((session, _)) = match_by_name(&sessions, called, rest) else { return (words.which_session)(&names()) };
                let name = called(session);
                let (mode, said) = match command {
                    "stop" => {
                        self.host.interrupt(&session.id);
                        return (words.stopped)(&name);
                    }
                    "remote" => {
                        self.host.remote(&session.id, true);
                        return (words.remote_on)(&name);
                    }
                    "follow" => (FollowMode::Follow, words.following),
                    "mute" => (FollowMode::Mute, words.muted),
                    _ => (FollowMode::Unfollow, words.unfollowed),
                };
                self.set_follow(bot_id, &session.id, mode);
                said(&name)
            }
            "reset" => {
                if let Some(bot) = self.state.borrow_mut().bot(bot_id) {
                    bot.conversation = None;
                }
                self.write();
                words.reset.to_owned()
            }
            _ => self.typed(bot_id, words.help),
        }
    }

    async fn run_command(&self, bot_id: &str, rest: &str) -> String {
        let words = &st().messengers;
        let triggers = self.host.triggers();
        let Some((trigger, payload)) = match_by_name(&triggers, |trigger| trigger.input.name.clone(), rest) else {
            return self.typed(bot_id, &(words.which_trigger)(&triggers.iter().map(|trigger| trigger.input.name.clone()).collect::<Vec<_>>()));
        };
        let name = &trigger.input.name;
        let run = self.host.fire(&trigger.id, (!payload.is_empty()).then_some(payload)).await;
        // its script runs, or it waits for a place: its session, if one comes, is not there yet
        let not_started_yet = matches!(run.outcome, TriggerRunOutcome::Script | TriggerRunOutcome::Seat);
        if let Some(session_id) = &run.session_id {
            self.state.borrow_mut().started.insert(format!("{bot_id}|{session_id}"));
        } else if not_started_yet {
            self.state.borrow_mut().scripted.push(Scripted { run_id: run.id.clone(), bot_id: bot_id.to_owned(), name: name.clone() });
        }
        match run.outcome {
            TriggerRunOutcome::Queued => (words.run_queued)(name),
            _ if not_started_yet || run.outcome == TriggerRunOutcome::Started => (words.run_started)(name),
            _ => (words.run_failed)(name, run.error.as_deref().unwrap_or(run.outcome.as_str())),
        }
    }
}
