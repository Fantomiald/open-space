//! Discord: its Gateway brings what comes in, so no public address is needed, and its API v10 takes the rest. Private
//! messages only (`DIRECT_MESSAGES`), whose text needs none of the rights Discord reviews. Reached only once the user
//! added a bot: discord.com, the Gateway under discord.gg, and the files under discordapp.com and discordapp.net.

#[cfg(test)]
mod tests;

use std::{cell::RefCell, collections::VecDeque, path::Path, rc::Rc, time::Duration};

use futures_util::{StreamExt, future::LocalBoxFuture, stream::FuturesUnordered};
use serde::Deserialize;
use serde_json::{Value, json};
use shared::types::{MessengerProblem, Secret};
use tokio::{
    task::spawn_local,
    time::{Instant, sleep, sleep_until},
};

use super::{
    bots::talk::{COMMANDS, NAMED_COMMANDS},
    chat::{
        Account, Asked, Body, Button, ButtonTone, ChatError, ChatFile, ChatMessage, Ears, Filled, Form, Id, Identity, Limits, Outgoing, Press, Replied, Sent, Transport, file_name,
        multipart, read_within, with_retry,
    },
    outside::{Call, Outside, Socket, before_retry, is_on},
    telegram::numbered,
};
use crate::{
    base::{json, text},
    i18n::st,
};

const API: &str = "https://discord.com/api/v10";
const USER_AGENT: &str = "DiscordBot (https://github.com/Fantomiald/snowkite, 1)";
/// Discord's limit for a message.
const MAX_CONTENT: usize = 2000;
/// The numbered messages of a long text: shorter ones when what is escaped in them makes them too long.
const PIECES: [usize; 4] = [1800, 1300, 900, 450];
/// Discord's limit for a file of a server without boosts.
const MAX_SEND: u64 = 10 * 1024 * 1024;
const MAX_FIELDS: usize = 5;
/// Discord's limit for a form's title and labels.
const MAX_LABEL: i64 = 45;
const TYPING: Duration = Duration::from_secs(8);
/// How long the answer to a command can take the place of its wait.
const KEPT_COMMANDS: usize = 50;

const DIRECT_MESSAGES: u64 = 1 << 12;
const VOICE_MESSAGE: u64 = 1 << 13;
const SUPPRESS_EMBEDS: u64 = 1 << 2;
const EPHEMERAL: u64 = 1 << 6;

/// The Gateway's messages, by their `op`.
mod op {
    pub const DISPATCH: u64 = 0;
    pub const HEARTBEAT: u64 = 1;
    pub const IDENTIFY: u64 = 2;
    pub const RESUME: u64 = 6;
    pub const RECONNECT: u64 = 7;
    pub const INVALID: u64 = 9;
    pub const HELLO: u64 = 10;
}

/// The answers to an interaction.
mod answer {
    pub const MESSAGE: u8 = 4;
    pub const THINKING: u8 = 5;
    pub const QUIET: u8 = 6;
    pub const FORM: u8 = 9;
}

/// The kinds of interaction.
mod interaction {
    pub const COMMAND: u64 = 2;
    pub const BUTTON: u64 = 3;
    pub const FORM: u64 = 5;
}

const WRONG_TOKEN: u16 = 4004;
/// Closed for good: what the bot asks for is refused.
const REFUSED: [u16; 5] = [4010, 4011, 4012, 4013, 4014];
/// The session cannot be resumed after these.
const SESSION_LOST: [u16; 5] = [1000, 1001, 4003, 4007, 4009];

#[derive(Deserialize)]
struct Attachment {
    filename: String,
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Author {
    bot: bool,
}

#[derive(Deserialize)]
struct Referenced {
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct Reference {
    message_id: Option<String>,
}

#[derive(Deserialize)]
struct DiscordMessage {
    id: String,
    channel_id: String,
    guild_id: Option<String>,
    #[serde(default)]
    content: String,
    #[serde(default)]
    flags: u64,
    #[serde(default)]
    author: Author,
    #[serde(default)]
    attachments: Vec<Attachment>,
    message_reference: Option<Reference>,
    referenced_message: Option<Referenced>,
}

/// What answers an interaction, for 15 minutes; `deferred`: a first answer was given, others follow it.
#[derive(Clone)]
struct Handle {
    id: String,
    token: String,
    application: String,
    deferred: bool,
}

impl Handle {
    fn read(raw: &Value) -> Self {
        let text = |name: &str| raw[name].as_str().unwrap_or_default().to_owned();
        Self { id: text("id"), token: text("token"), application: text("application_id"), deferred: raw["deferred"] == true }
    }

    fn write(&self) -> Value {
        json!({ "id": self.id, "token": self.token, "application_id": self.application, "deferred": self.deferred })
    }
}

/// What Discord calls a session: what came while the connection was cut is sent again when it is resumed.
struct Session {
    id: String,
    url: String,
    seq: Value,
}

type Interactions<'a> = FuturesUnordered<LocalBoxFuture<'a, ()>>;

/// How a connection ended.
struct Ended {
    code: u16,
    /// it had worked
    ready: bool,
}

fn escaped(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    for character in text.chars() {
        if r"\*_~`|>#[]<@".contains(character) {
            said.push('\\');
        }
        said.push(character);
    }
    said
}

/// A text as written, whatever it holds: a block it cannot close.
fn in_block(text: &str) -> String {
    format!("```\n{}\n```", text.replace("```", "`\u{200b}`\u{200b}`"))
}

/// A text as Discord takes it, its Markdown read; one sent raw keeps its title in bold and the rest in a block.
fn content(body: Body<'_>) -> String {
    if !body.raw {
        return body.whole();
    }
    let (title, detail) = body.text.split_once('\n').unwrap_or((body.text, ""));
    let title = if title.is_empty() { String::new() } else { format!("**{}**", escaped(title)) };
    let detail = if text::trim(detail).is_empty() { String::new() } else { in_block(detail) };
    [title.as_str(), &detail, body.note.unwrap_or_default()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n")
}

fn fits(body: Body<'_>) -> bool {
    text::len(&content(body)) <= MAX_CONTENT
}

/// The rows of buttons, five of five at most.
fn rows(buttons: &[Vec<Button>]) -> Value {
    let flat: Vec<Button>;
    let rows: Vec<&[Button]> = if buttons.len() <= 5 && buttons.iter().all(|row| row.len() <= 5) {
        buttons.iter().map(Vec::as_slice).collect()
    } else {
        flat = buttons.concat();
        flat.chunks(5).take(5).collect()
    };
    let button = |button: &Button| {
        let style = match button.tone() {
            ButtonTone::Send => 1,
            ButtonTone::Choice => 2,
            ButtonTone::Yes => 3,
            ButtonTone::No => 4,
        };
        json!({ "type": 2, "style": style, "label": button.text, "custom_id": button.callback_data })
    };
    rows.into_iter().filter(|row| !row.is_empty()).map(|row| json!({ "type": 1, "components": row.iter().map(button).collect::<Vec<_>>() })).collect()
}

/// The bot's commands, in its private chat only (`contexts`).
fn commands() -> Value {
    let words = &st().messengers;
    let command = |name: &&str| {
        let mut command = json!({ "name": name, "description": words.commands.get(name), "type": 1, "contexts": [1] });
        if NAMED_COMMANDS.contains(name) {
            command["options"] = json!([{ "type": 3, "name": "text", "description": words.command_text, "required": true }]);
        }
        command
    };
    COMMANDS.iter().map(command).collect()
}

fn is_gateway(url: &str) -> bool {
    is_on(url, "wss", "discord.gg")
}

fn is_file(url: &str) -> bool {
    ["discordapp.com", "discordapp.net"].iter().any(|domain| is_on(url, "https", domain))
}

fn sent(message: &Value) -> Result<Sent, ChatError> {
    let id = |name: &str| message[name].as_str().and_then(Id::text);
    let chat = id("channel_id").ok_or_else(|| ChatError::new(0, "Discord answered something else than a message"))?;
    Ok(Sent { id: id("id"), chat })
}

fn read(message: DiscordMessage) -> Option<ChatMessage> {
    if message.guild_id.is_some() || message.author.bot {
        return None;
    }
    let voice = message.flags & VOICE_MESSAGE != 0;
    let id = Id::text(&message.id);
    let quoted = message.referenced_message.map(|replied| replied.content).unwrap_or_default();
    Some(ChatMessage {
        chat: Id::text(&message.channel_id)?,
        private: true,
        id: id.clone(),
        answer_to: id,
        text: message.content,
        files: message.attachments.into_iter().map(|file| ChatFile { name: file.filename, source: file.url, voice }).collect(),
        reply_to: message.message_reference.and_then(|reference| Id::text(&reference.message_id?)).map(|id| Replied { id, text: quoted }),
    })
}

/// A part of a heartbeat's time: every bot started at once does not beat at once.
fn jitter(every: Duration) -> Duration {
    every.mul_f64(f64::from(u16::from_le_bytes(crate::base::random())) / 65536.0)
}

/// The API over [`Outside`].
#[derive(Clone)]
struct Api(Rc<dyn Outside>);

impl Api {
    async fn request(&self, token: Option<&Secret>, method: &'static str, route: &str, content_type: Option<&str>, body: Vec<u8>) -> Result<Value, ChatError> {
        with_retry(async || {
            let mut headers = vec![("user-agent", USER_AGENT.to_owned())];
            headers.extend(token.map(|token| ("authorization", format!("Bot {}", token.expose()))));
            headers.extend(content_type.map(|kind| ("content-type", kind.to_owned())));
            let reply = self.0.call(Call { method, url: format!("{API}{route}"), headers, body: body.clone() }).await?;
            let said = reply.json();
            if reply.ok() {
                return Ok(said);
            }
            let code = match said["code"].as_u64() {
                // the chat is gone
                Some(10003) => 403,
                Some(40005) => 413,
                _ => reply.status.into(),
            };
            let retry_after = (reply.status == 429).then(|| said["retry_after"].as_f64().or(reply.retry_after)).flatten();
            Err(ChatError { code, description: said["message"].as_str().map_or_else(|| format!("Discord answered {}", reply.status), str::to_owned), retry_after })
        })
        .await
    }

    async fn json(&self, token: Option<&Secret>, method: &'static str, route: &str, body: &Value) -> Result<Value, ChatError> {
        self.request(token, method, route, Some("application/json"), json::stringify(body).into_bytes()).await
    }

    async fn respond(&self, handle: &Handle, kind: u8, data: Option<Value>) -> Result<(), ChatError> {
        let mut body = json!({ "type": kind });
        if let Some(data) = data {
            body["data"] = data;
        }
        self.json(None, "POST", &format!("/interactions/{}/{}/callback", handle.id, handle.token), &body).await.map(drop)
    }
}

pub struct Discord {
    api: Api,
    /// the commands whose answer takes the place of their wait, by the id their message was given
    waiting: Rc<RefCell<VecDeque<(String, Handle)>>>,
}

fn message_body(body: Body<'_>, buttons: &[Vec<Button>]) -> Value {
    json!({ "content": content(body), "components": rows(buttons), "allowed_mentions": { "parse": [] }, "flags": SUPPRESS_EMBEDS })
}

impl Discord {
    pub fn new(outside: Rc<dyn Outside>) -> Self {
        Self { api: Api(outside), waiting: Rc::default() }
    }

    async fn upload(&self, account: &Account, chat: &Id, bytes: &[u8], name: &str, caption: &str) -> Result<Sent, ChatError> {
        let about = json::stringify(&json!({ "content": caption, "allowed_mentions": { "parse": [] } }));
        let (content_type, form) = multipart(&[("payload_json", &about)], "files[0]", name, bytes);
        sent(&self.api.request(Some(&account.token), "POST", &format!("/channels/{chat}/messages"), Some(&content_type), form).await?)
    }

    /// A command, a button or a form of the linked chat: Discord wants an answer within three seconds, so it is told to
    /// wait before anything is done. One from elsewhere is not even answered.
    async fn interact(&self, raw: &Value, ears: &dyn Ears) {
        let data = &raw["data"];
        let Some(chat) = raw["channel_id"].as_str().and_then(Id::text).filter(|chat| raw["guild_id"].is_null() && ears.chat().as_ref() == Some(chat)) else { return };
        let mut handle = Handle { deferred: true, ..Handle::read(raw) };
        let pressed = data["custom_id"].as_str().unwrap_or_default().to_owned();
        let api = self.api.clone();
        match raw["type"].as_u64() {
            Some(interaction::COMMAND) => {
                let id = format!("command:{}", handle.id);
                {
                    let mut waiting = self.waiting.borrow_mut();
                    waiting.push_back((id.clone(), handle.clone()));
                    if waiting.len() > KEPT_COMMANDS {
                        waiting.pop_front();
                    }
                }
                if api.respond(&handle, answer::THINKING, None).await.is_err() {
                    // answered in the chat then
                    self.waiting.borrow_mut().retain(|(each, _)| *each != id);
                }
                let rest = data["options"][0]["value"].as_str().unwrap_or_default();
                let text = format!("/{} {rest}", data["name"].as_str().unwrap_or_default());
                ears.message(ChatMessage { chat, private: true, id: None, answer_to: Id::text(&id), text, files: Vec::new(), reply_to: None });
            }
            Some(interaction::BUTTON) => {
                // a form is itself the first answer
                handle.deferred = !pressed.starts_with("k:");
                let press = Press { chat: Some(chat), message: raw["message"]["id"].as_str().and_then(Id::text), data: pressed, handle: handle.write() };
                if handle.deferred {
                    // what it does is done even when Discord did not hear it
                    let _ = api.respond(&handle, answer::QUIET, None).await;
                }
                ears.press(press).await;
            }
            Some(interaction::FORM) => {
                let _ = api.respond(&handle, answer::QUIET, None).await;
                let mut fields: Vec<(u64, Secret)> = json::as_array(&data["components"])
                    .iter()
                    .flat_map(|row| if row["component"].is_object() { std::slice::from_ref(&row["component"]) } else { json::as_array(&row["components"]) })
                    .map(|field| {
                        (field["custom_id"].as_str().and_then(|at| at.parse().ok()).unwrap_or_default(), Secret::from(field["value"].as_str().unwrap_or_default().to_owned()))
                    })
                    .collect();
                fields.sort_by_key(|(at, _)| *at);
                ears.form(Filled { chat, data: pressed, values: fields.into_iter().map(|(_, value)| value).collect(), handle: handle.write() }).await;
            }
            _ => {}
        }
    }

    /// The Gateway's address: the session's to resume it, else asked for.
    async fn gateway(&self, token: &Secret, session: Option<&Session>) -> Result<String, ChatError> {
        let url = match session {
            Some(session) => session.url.clone(),
            None => self.api.request(Some(token), "GET", "/gateway/bot", None, Vec::new()).await?["url"].as_str().unwrap_or_default().to_owned(),
        };
        if is_gateway(&url) { Ok(url) } else { Err(ChatError::new(0, "unexpected gateway")) }
    }

    async fn read_gateway<'a>(&'a self, account: Account, ears: &'a dyn Ears) {
        let token = &account.token;
        let mut session: Option<Session> = None;
        let mut failures = 0;
        // those a connection brought go on through the next one
        let mut interactions = Interactions::new();
        loop {
            let url = match self.gateway(token, session.as_ref()).await {
                Ok(url) => url,
                Err(error) => {
                    session = None;
                    failures += 1;
                    let (problem, wait) = if error.code == 401 { (MessengerProblem::Token, Duration::from_secs(60)) } else { (MessengerProblem::Network, before_retry(failures)) };
                    ears.problem(Some(problem));
                    sleep(wait).await;
                    continue;
                }
            };
            let ended = match self.api.0.open(format!("{}/?v=10&encoding=json", url.trim_end_matches('/'))).await {
                Some(socket) => self.converse(socket, token, &mut session, &mut interactions, ears).await,
                None => Ended { code: 0, ready: false },
            };
            if ended.code == WRONG_TOKEN || REFUSED.contains(&ended.code) {
                session = None;
                ears.problem(Some(if ended.code == WRONG_TOKEN { MessengerProblem::Token } else { MessengerProblem::Network }));
                sleep(Duration::from_secs(60)).await;
                continue;
            }
            if SESSION_LOST.contains(&ended.code) {
                session = None;
            }
            if ended.ready {
                failures = 0;
                sleep(Duration::from_secs(1)).await;
                continue;
            }
            failures += 1;
            if failures > 1 {
                ears.problem(Some(MessengerProblem::Network));
            }
            if failures > 2 {
                session = None;
            }
            sleep(before_retry(failures)).await;
        }
    }

    /// One connection, until it ends.
    async fn converse<'a>(&'a self, mut socket: Socket, token: &Secret, session: &mut Option<Session>, interactions: &mut Interactions<'a>, ears: &'a dyn Ears) -> Ended {
        let mut ready = false;
        let mut every = Duration::MAX;
        let mut beat_at: Option<Instant> = None;
        let beat = |session: &Option<Session>| json!({ "op": op::HEARTBEAT, "d": session.as_ref().map(|session| &session.seq) });
        loop {
            let message = tokio::select! {
                message = socket.next() => match message {
                    Ok(message) => message,
                    Err(code) => return Ended { code, ready },
                },
                () = async { match beat_at { Some(at) => sleep_until(at).await, None => std::future::pending().await } } => {
                    socket.send(beat(session));
                    beat_at = Some(Instant::now() + every);
                    continue;
                }
                Some(()) = interactions.next() => continue,
            };
            let (data, kind) = (&message["d"], message["t"].as_str());
            if let Some(session) = session.as_mut().filter(|_| message["s"].is_u64()) {
                session.seq = message["s"].clone();
            }
            match message["op"].as_u64() {
                Some(op::HELLO) => {
                    every = Duration::from_millis(data["heartbeat_interval"].as_u64().unwrap_or(41_250).max(1000));
                    beat_at = Some(Instant::now() + jitter(every));
                    socket.send(match session {
                        Some(session) => json!({ "op": op::RESUME, "d": { "token": token.expose(), "session_id": session.id, "seq": session.seq } }),
                        None => {
                            let properties = json!({ "os": std::env::consts::OS, "browser": "snowkite", "device": "snowkite" });
                            json!({ "op": op::IDENTIFY, "d": { "token": token.expose(), "intents": DIRECT_MESSAGES, "properties": properties } })
                        }
                    });
                }
                Some(op::HEARTBEAT) => socket.send(beat(session)),
                Some(op::RECONNECT) => return Ended { code: 0, ready },
                Some(op::INVALID) => {
                    if *data != true {
                        *session = None;
                    }
                    return Ended { code: 0, ready };
                }
                Some(op::DISPATCH) => match kind {
                    Some("READY") => {
                        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
                        *session = Some(Session { id: text(&data["session_id"]), url: text(&data["resume_gateway_url"]), seq: message["s"].clone() });
                        ready = true;
                        let application = text(&data["application"]["id"]);
                        ears.identity(Identity {
                            username: text(&data["user"]["username"]),
                            install: Some(format!("https://discord.com/oauth2/authorize?client_id={application}&scope=bot+applications.commands&permissions=0&integration_type=0")),
                            chat: Some(format!("https://discord.com/users/{}", text(&data["user"]["id"]))),
                        });
                        ears.problem(None);
                        let (api, token) = (self.api.clone(), token.clone());
                        spawn_local(async move {
                            // without them the bot still answers what is written
                            let _ = api.json(Some(&token), "PUT", &format!("/applications/{application}/commands"), &commands()).await;
                        });
                    }
                    Some("RESUMED") => {
                        ready = true;
                        ears.problem(None);
                    }
                    Some("MESSAGE_CREATE") => match serde_json::from_value(data.clone()) {
                        Ok(message) => {
                            if let Some(message) = read(message) {
                                ears.message(message);
                            }
                        }
                        // said without what it holds, which may be keys
                        Err(_) => ears.log("messengers: cannot read a message", None),
                    },
                    Some("INTERACTION_CREATE") => {
                        let raw = data.clone();
                        interactions.push(Box::pin(async move { self.interact(&raw, ears).await }));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

impl Transport for Discord {
    fn limits(&self) -> Limits {
        Limits { piece: PIECES[0], caption: 1500, gap: Duration::from_secs(1), fields: Some(MAX_FIELDS), command: "/" }
    }

    fn fits(&self, body: Body<'_>) -> bool {
        fits(body)
    }

    fn pieces(&self, text: &str, raw: bool) -> Vec<String> {
        if fits(Body::raw(text, raw)) {
            return vec![text.to_owned()];
        }
        let mut parts = Vec::new();
        for piece in PIECES {
            parts = numbered(text, piece);
            if parts.iter().all(|part| fits(Body::raw(part, raw))) {
                break;
            }
        }
        parts
    }

    fn listen<'a>(&'a self, account: Account, ears: &'a dyn Ears) -> LocalBoxFuture<'a, ()> {
        Box::pin(self.read_gateway(account, ears))
    }

    fn send<'a>(&'a self, account: &'a Account, chat: &'a Id, message: Outgoing<'a>) -> Asked<'a, Sent> {
        Box::pin(async move {
            let mut body = message_body(message.body, message.buttons);
            let to = message.reply_to.map(Id::to_string);
            let command = to.as_ref().and_then(|to| {
                let mut waiting = self.waiting.borrow_mut();
                let at = waiting.iter().position(|(id, _)| id == to)?;
                waiting.remove(at)
            });
            if let Some((_, command)) = command {
                let route = format!("/webhooks/{}/{}/messages/@original", command.application, command.token);
                return sent(&self.api.json(None, "PATCH", &route, &body).await?);
            }
            if let Some(to) = to.filter(|to| !to.starts_with("command:")) {
                body["message_reference"] = json!({ "message_id": to, "fail_if_not_exists": false });
            }
            sent(&self.api.json(Some(&account.token), "POST", &format!("/channels/{chat}/messages"), &body).await?)
        })
    }

    fn edit<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()> {
        Box::pin(async move { self.api.json(Some(&account.token), "PATCH", &format!("/channels/{chat}/messages/{message}"), &message_body(body, buttons)).await.map(drop) })
    }

    fn edit_buttons<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, _body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()> {
        Box::pin(
            async move { self.api.json(Some(&account.token), "PATCH", &format!("/channels/{chat}/messages/{message}"), &json!({ "components": rows(buttons) })).await.map(drop) },
        )
    }

    fn remove<'a>(&'a self, _account: &'a Account, _chat: &'a Id, _message: &'a Id) -> Asked<'a, ()> {
        Box::pin(std::future::ready(Err(ChatError::new(400, "a bot cannot delete a message of the user"))))
    }

    fn send_file<'a>(&'a self, account: &'a Account, chat: &'a Id, file: &'a Path, caption: &'a str) -> Asked<'a, Sent> {
        Box::pin(async move { self.upload(account, chat, &read_within(file, MAX_SEND).await?, &file_name(file), caption).await })
    }

    fn send_text<'a>(&'a self, account: &'a Account, chat: &'a Id, name: &'a str, text: &'a str) -> Asked<'a, Sent> {
        Box::pin(self.upload(account, chat, text.as_bytes(), name, ""))
    }

    fn download<'a>(&'a self, _account: &'a Account, source: &'a str) -> Asked<'a, Vec<u8>> {
        Box::pin(async move {
            if !is_file(source) {
                return Err(ChatError::new(400, "not a file of Discord"));
            }
            let reply = self.api.0.call(Call { method: "GET", url: source.to_owned(), ..Call::default() }).await?;
            if reply.ok() { Ok(reply.body) } else { Err(ChatError::new(reply.status.into(), "Discord did not give the file")) }
        })
    }

    fn busy<'a>(&'a self, account: &'a Account, chat: &'a Id, _message: Option<&'a Id>) -> LocalBoxFuture<'a, ()> {
        Box::pin(async move {
            loop {
                let _ = self.api.request(Some(&account.token), "POST", &format!("/channels/{chat}/typing"), None, Vec::new()).await;
                sleep(TYPING).await;
            }
        })
    }

    fn acknowledge<'a>(&'a self, _account: &'a Account, handle: &'a Value, text: Option<&'a str>) -> Asked<'a, ()> {
        Box::pin(async move {
            let handle = Handle::read(handle);
            let said = text.map(|text| json!({ "content": text, "flags": EPHEMERAL, "allowed_mentions": { "parse": [] } }));
            match (handle.deferred, said) {
                (false, Some(said)) => self.api.respond(&handle, answer::MESSAGE, Some(said)).await,
                (false, None) => self.api.respond(&handle, answer::QUIET, None).await,
                (true, Some(said)) => self.api.json(None, "POST", &format!("/webhooks/{}/{}", handle.application, handle.token), &said).await.map(drop),
                (true, None) => Ok(()),
            }
        })
    }

    fn open_form<'a>(&'a self, _account: &'a Account, handle: &'a Value, form: Form<'a>) -> Asked<'a, ()> {
        Box::pin(async move {
            let short = |text: &str| text::slice(text, 0, Some(MAX_LABEL));
            let field =
                |(at, name): (usize, &String)| json!({ "type": 18, "label": short(name), "component": { "type": 4, "custom_id": at.to_string(), "style": 1, "required": true } });
            let fields: Vec<Value> = form.fields.iter().enumerate().map(field).collect();
            self.api.respond(&Handle::read(handle), answer::FORM, Some(json!({ "custom_id": form.data, "title": short(form.title), "components": fields }))).await
        })
    }
}
