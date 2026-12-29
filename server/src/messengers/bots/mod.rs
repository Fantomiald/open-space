//! Bots: what comes in and what goes out.
//!
//! The messengers (shared/messengers.ts) are the user's Telegram, Discord and Slack bots, kept in
//! OFFICE_DIR/messengers.json (readable by the user's account only: it holds their tokens, never sent to the page nor
//! readable by a session's file tools).
//!
//! Each linked bot is told, every couple of seconds, about the sessions it follows (a trigger's runs that name it, the
//! sessions it started or passed a reply or an answer to, or every session when `all_sessions`; not one of those it
//! started or answered while Remote Control is on, since the Claude app already shows it, unless /follow asks for it,
//! and never one /unfollow dropped): what they wait for, with buttons to answer (a permission, a question), when they
//! finish or stop on an error, and the files they send. An answer given in Snowkite removes the buttons. What a session of
//! a pipeline waits for is told to every linked bot, followed or not, and nothing else of it.
//! Keys are given by replying to their request with the values: the reply is deleted from the chat at once and its
//! text only goes to the session's key store, like the box in Snowkite (never to its conversation, the agent nor the
//! log). Where a bot cannot delete a message of the user (Discord, Slack), a button opens a form for them, and a reply to
//! the request is not read. Any other reply to one of these messages goes to its session, files included; commands start, stop and list
//! sessions and triggers; plain words go to a small agent driving Snowkite through its MCP server (`talk::agent`), which
//! never answers a permission.
//!
//! `talk` holds what comes in and the sending of messages, `news` what is told and when and what the buttons do. The
//! state is here, for both.

pub mod news;
pub mod talk;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use futures_util::future::LocalBoxFuture;
use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};
use shared::{
    accounts::messengers::{MESSENGER_KINDS, is_messenger_id},
    types::{
        FollowMode, LimitChoice, LimitQuestion, LoggedEvent, MessengerKind, MessengerProblem, PermissionDecision, Question, Secret, SecretEntry, SessionInfo, SessionState,
        Trigger, TriggerRun,
    },
};
use tokio::sync::{oneshot, watch};

use crate::{
    base::now_ms,
    claude::stream::diffs::WholeRequest,
    messengers::{
        chat::{Account, Id, Identity, Press, Transport},
        discord::Discord,
        outside::Outside,
        slack::Slack,
        telegram::{Telegram, voice::VoiceError},
    },
};

/// The messages kept to route a reply to its session.
const KEPT_REPLIES: usize = 500;

/// What the bots are given.
pub trait BotsHost {
    fn sessions(&self) -> Vec<SessionInfo>;
    fn events(&self, session_id: &str, after: f64) -> Vec<LoggedEvent>;
    fn last_words(&self, session_id: &str) -> String;
    /// the run said its turn has nothing for the user (finish_run with quiet): its end is not told, its files and an error still are
    fn quiet(&self, _session_id: &str) -> bool {
        false
    }
    fn triggers(&self) -> Vec<Trigger>;
    /// a run as it is now, for one said to have started before it had
    fn run(&self, run_id: &str) -> Option<TriggerRun>;
    /// the user's name, as the agents of a pipeline mention them (@Name): such a message goes to the linked chats
    fn user(&self) -> String {
        String::new()
    }
    /// a permission still waiting, with all of its input; None: its detail is all there is
    fn whole_request(&self, _session_id: &str, _request_id: &str) -> Option<WholeRequest> {
        None
    }
    fn answer(&self, session_id: &str, request_id: &str, decision: PermissionDecision) -> Result<(), String>;
    fn reply(&self, session_id: &str, request_id: &str, answers: &Value) -> Result<(), String>;
    fn send(&self, session_id: &str, text: &str, files: Vec<String>) -> Result<(), String>;
    fn interrupt(&self, session_id: &str);
    fn remote(&self, session_id: &str, enabled: bool);
    fn fire(&self, trigger_id: &str, payload: Option<String>) -> LocalBoxFuture<'static, TriggerRun>;
    fn start_session(&self, cwd: String, prompt: String) -> LocalBoxFuture<'static, Result<SessionInfo, String>>;
    /// the project folders a session can start in
    fn folders(&self) -> Vec<String>;
    /// keeps a file sent to the bot, as an upload a session can open; its id
    fn save_upload(&self, name: &str, bytes: &[u8]) -> Result<String, String>;
    /// where a file a session sent is kept
    fn attachment(&self, stored: &str) -> Option<PathBuf>;
    /// answers plain words; `conversation`: to resume, None for a new one; gives back the answer and the conversation to
    /// resume next
    fn agent(&self, bot_id: String, model: String, text: String, conversation: Option<String>) -> LocalBoxFuture<'static, (String, Option<String>)>;
    /// keeps the keys replied to a request for them (`request_id`, its wait), as the box in Snowkite does: the names kept;
    /// an error when none is
    fn give_secrets(&self, session_id: &str, request_id: &str, entries: &[SecretEntry]) -> Result<Vec<String>, String>;
    /// the user's go (or no) for a pipeline member that waits for it, with their words; false when it no longer waits
    fn team_go(&self, run_id: String, member_id: String, go: bool, words: String) -> LocalBoxFuture<'static, Result<bool, String>>;
    /// the questions Claude's usage limit asks now, one for all the sessions it stopped
    fn limit_questions(&self) -> Vec<LimitQuestion> {
        Vec::new()
    }
    /// what a limit question says now: its title and its body
    fn limit_words(&self, _question: &LimitQuestion) -> Option<(String, String)> {
        None
    }
    /// what a limit question offers now, as buttons: each text and its choice
    fn limit_options(&self, _question: &LimitQuestion) -> Vec<(String, LimitChoice)> {
        Vec::new()
    }
    /// the answer to a limit question; false when it is no longer open
    fn limit_answer(&self, _question_id: &str, _choice: &str) -> bool {
        false
    }
    fn on_change(&self);
    fn log(&self, message: &str, error: Option<&str>);
    fn now(&self) -> f64 {
        now_ms() as f64
    }
    fn zone(&self) -> TimeZone {
        TimeZone::system()
    }
    /// the bytes of a voice message and the locale, to what is said in it
    fn transcribe(&self, bytes: Vec<u8>, locale: String) -> LocalBoxFuture<'static, Result<String, VoiceError>>;
}

/// The bots: one for the server, its state shared by what reads each bot, what answers and what tells them.
pub struct Messengers {
    host: Rc<dyn BotsHost>,
    file: PathBuf,
    apps: Apps,
    state: RefCell<State>,
}

/// The chat apps, each with what reaches it.
pub struct Apps {
    telegram: Rc<dyn Transport>,
    discord: Rc<dyn Transport>,
    slack: Rc<dyn Transport>,
}

impl Apps {
    pub fn new(telegram: Telegram, outside: Rc<dyn Outside>) -> Self {
        Self { telegram: Rc::new(telegram), discord: Rc::new(Discord::new(outside.clone())), slack: Rc::new(Slack::new(outside)) }
    }

    fn of(&self, kind: &MessengerKind) -> Rc<dyn Transport> {
        match kind {
            MessengerKind::Discord => self.discord.clone(),
            MessengerKind::Slack => self.slack.clone(),
            _ => self.telegram.clone(),
        }
    }
}

#[derive(Default)]
struct State {
    bots: Vec<Stored>,
    /// by pipeline session, the last turn whose mention of the user was looked at
    mentioned: HashMap<String, f64>,
    /// when the bots started: a session there before has its earlier mentions not sent again
    since: f64,
    problems: HashMap<String, MessengerProblem>,
    /// what its app said of each bot
    identities: HashMap<String, Identity>,
    /// what reads each bot, ended when it is dropped
    polling: HashMap<String, oneshot::Sender<()>>,
    /// what looks at the sessions, ended when it is dropped
    timer: Option<oneshot::Sender<()>>,
    /// the requests shown in the chats, by `bot|session|request`
    sent: HashMap<String, ShownRef>,
    /// what the buttons stand for, by the id they carry
    choices: HashMap<String, Rc<RefCell<Choice>>>,
    /// the choices of each limit question sent, by its key (`bot|limit|question`), in the order of its buttons
    limit_choices: HashMap<String, Vec<LimitChoice>>,
    goes: Capped<GoAsk>,
    /// which session a message is about, by `bot|message`, for replies
    about: Capped<String>,
    /// the keys a wait asks for, by its `bot|session|request` key like `sent`, until it is settled
    key_waits: HashMap<String, KeyWait>,
    /// the messages that asked for keys, by `bot|message`, with their wait's key: kept once it is settled, so a late reply
    /// is deleted too
    key_messages: Capped<String>,
    /// what was last seen of each session, by `bot|session`
    seen: HashMap<String, Seen>,
    /// the sessions a bot started (by `/new` or its agent): it hears of them
    started: HashSet<String>,
    /// the runs a bot said had started before they had: it follows the session that comes, or says why none did
    scripted: Vec<Scripted>,
    /// the sessions a bot passed a reply or an answer to a question: it hears of them like those it started
    replied: HashSet<String>,
    /// the pipeline sessions a bot answered a question of without following them: not one to follow for that, but left to
    /// the Claude app like those it wrote to
    answered_unfollowed: HashSet<String>,
    /// the sessions a bot was told to follow (`/follow`) or to leave alone (`/unfollow`), whatever else says
    forced: HashMap<String, FollowMode>,
    awaited: HashMap<String, Awaited>,
    stopped: bool,
    /// the series of each bot, sent one after the other so that their messages never mix
    outbox: Turns,
    /// when the last message went to each chat, by `bot|chat`
    last_sent: HashMap<String, tokio::time::Instant>,
    ticking: bool,
    /// the plain words of each bot, answered one after the other (they resume the same conversation)
    asking: Turns,
    /// the messages of each bot, handled one after the other while its buttons are answered at once
    inbox: Turns,
    /// the user's last plain words to each bot: what its agent passes on unchanged reaches a session as theirs
    heard: HashMap<String, String>,
    /// the wrong link codes each bot not linked yet was sent since its code was made
    link_tries: HashMap<String, usize>,
}

/// What a chat is given one at a time, by bot: each waits for the lock, in the order it asked.
type Turns = HashMap<String, Arc<tokio::sync::Mutex<()>>>;

/// A bot as `messengers.json` keeps it. A field of the wrong kind reads as absent rather than losing the bot, and the
/// fields this server does not know are written back.
struct Stored {
    id: String,
    kind: MessengerKind,
    name: String,
    token: Secret,
    /// the second key of a Slack app
    app_token: Option<Secret>,
    chat_id: Option<Id>,
    username: Option<String>,
    link_code: Option<Secret>,
    /// when the link code was made (ms); absent in a file from before: the code is stale, and replaced
    link_code_at: Option<f64>,
    all_sessions: bool,
    mark_relayed: Option<bool>,
    model: String,
    /// the agent's conversation, resumed from one message to the next
    conversation: Option<String>,
    /// the messages that asked for keys, kept on disk: a reply after a restart is deleted, never passed to the agent
    key_requests: Option<Vec<Id>>,
    last_asked: Option<f64>,
    rest: Map<String, Value>,
}

impl Stored {
    fn read(raw: Value) -> Option<Self> {
        let Value::Object(mut fields) = raw else { return None };
        let mut take = |name: &str| fields.shift_remove(name).unwrap_or_default();
        let text = |value: Value| if let Value::String(text) = value { Some(text) } else { None };
        let id = text(take("id")).filter(|id| is_messenger_id(id))?;
        let token = Secret::from(text(take("token"))?);
        // one without a kind is Telegram's, one of an app this version does not know is left out
        let kind = match take("kind") {
            Value::String(kind) => MESSENGER_KINDS.into_iter().find(|known| known.as_str() == kind)?,
            _ => MessengerKind::Telegram,
        };
        let read_id = |raw: Value| serde_json::from_value::<Id>(raw).ok();
        let chat_id = read_id(take("chatId"));
        // only a private chat is linked (its id is positive): a group or a channel linked by an earlier version is
        // forgotten, with what the agent was told there
        let group = matches!(chat_id, Some(Id::Number(id)) if id < 0);
        Some(Self {
            id,
            kind,
            token,
            app_token: text(take("appToken")).map(Secret::from),
            name: text(take("name")).unwrap_or_default(),
            chat_id: chat_id.filter(|_| !group),
            username: text(take("username")),
            link_code: text(take("linkCode")).map(Secret::from),
            link_code_at: take("linkCodeAt").as_f64(),
            all_sessions: take("allSessions") == true,
            mark_relayed: take("markRelayed").as_bool(),
            model: text(take("model")).unwrap_or_default(),
            conversation: text(take("conversation")).filter(|_| !group),
            key_requests: take("keyRequests").as_array().map(|ids| ids.iter().cloned().filter_map(read_id).collect()),
            last_asked: take("lastAsked").as_f64(),
            rest: fields,
        })
    }

    fn write(&self) -> Value {
        let mut fields = Map::new();
        let mut put = |name: &str, value: Value| fields.insert(name.to_owned(), value);
        put("id", json!(self.id));
        put("kind", json!(self.kind));
        put("name", json!(self.name));
        put("token", json!(self.token.expose()));
        if let Some(token) = &self.app_token {
            put("appToken", json!(token.expose()));
        }
        put("chatId", json!(self.chat_id));
        put("username", json!(self.username));
        put("linkCode", json!(self.link_code.as_ref().map(Secret::expose)));
        if let Some(at) = self.link_code_at {
            put("linkCodeAt", json!(at as i64));
        }
        put("allSessions", json!(self.all_sessions));
        if let Some(mark) = self.mark_relayed {
            put("markRelayed", json!(mark));
        }
        put("model", json!(self.model));
        put("conversation", json!(self.conversation));
        if let Some(requests) = &self.key_requests {
            put("keyRequests", json!(requests));
        }
        if let Some(at) = self.last_asked {
            put("lastAsked", json!(at as i64));
        }
        fields.extend(self.rest.clone());
        Value::Object(fields)
    }

    fn account(&self) -> Account {
        Account { token: self.token.clone(), app_token: self.app_token.clone() }
    }
}

/// What a button's message remembers it for.
#[derive(Clone)]
enum Received {
    /// a reply to it goes to this session
    Session(String),
    /// a reply to it holds the keys of this wait (`sent`'s key)
    Keys(String),
}

/// A request shown in a chat: all its messages (`ids`), and the last one, with the buttons (`message_id`, None until all
/// are there) and its text.
#[derive(Default)]
struct Shown {
    chat_id: Option<Id>,
    message_id: Option<Id>,
    text: String,
    ids: Vec<Id>,
    /// sent as written, as a Markdown link would hide its address
    raw: bool,
    /// what each of its messages is remembered for, as it arrives
    received: Option<Received>,
    /// ends once all its messages are there, or never will be: the sender is dropped then
    arriving: Option<watch::Receiver<()>>,
}

type ShownRef = Rc<RefCell<Shown>>;

/// What a button stands for. `offered`: the data of the buttons of a permission or of keys, the only presses it takes.
struct Choice {
    bot_id: String,
    session_id: String,
    request_id: String,
    questions: Option<Vec<Question>>,
    answers: Map<String, Value>,
    picked: Vec<String>,
    offered: Option<Vec<String>>,
}

/// The keys a wait asks for (`os-secret ask`), in the order their values are replied.
#[derive(Clone)]
struct KeyWait {
    session_id: String,
    request_id: String,
    names: Vec<String>,
}

/// A pipeline member's go asked in a chat: the words replied to one of its messages go with the answer.
#[derive(Clone)]
struct GoAsk {
    bot_id: String,
    run_id: String,
    member_id: String,
    words: String,
    shown: ShownRef,
}

struct Seen {
    seq: f64,
    busy: bool,
    state: SessionState,
}

struct Awaited {
    after: f64,
    started: bool,
}

struct Scripted {
    run_id: String,
    bot_id: String,
    name: String,
}

/// Whether a press is under this message, in the bot's chat.
fn pressed_under(press: &Press, chat: Option<&Id>, message: Option<&Id>) -> bool {
    press.chat.is_some() && press.chat.as_ref() == chat && press.message.is_some() && press.message.as_ref() == message
}

/// The newest [`KEPT_REPLIES`] entries by key, the oldest forgotten first.
struct Capped<V>(VecDeque<(String, V)>);

impl<V> Default for Capped<V> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<V> Capped<V> {
    fn get(&self, key: &str) -> Option<&V> {
        self.0.iter().find(|(each, _)| each == key).map(|(_, value)| value)
    }

    fn set(&mut self, key: String, value: V) {
        match self.0.iter_mut().find(|(each, _)| *each == key) {
            Some(kept) => kept.1 = value,
            None => self.0.push_back((key, value)),
        }
        if self.0.len() > KEPT_REPLIES {
            self.0.pop_front();
        }
    }

    fn remove(&mut self, key: &str) -> Option<V> {
        let at = self.0.iter().position(|(each, _)| each == key)?;
        self.0.remove(at).map(|(_, value)| value)
    }

    fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.0.retain(|(key, _)| keep(key));
    }
}
