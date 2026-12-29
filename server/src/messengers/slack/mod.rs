//! Slack in Socket Mode: the app-level key (`xapp-`) opens the socket that brings what comes in, so no public address is
//! needed, and the bot's (`xoxb-`) does the rest. Private messages only (`im:history`). Reached only once the user added a
//! bot: slack.com, its socket under it, and the files of files.slack.com.

#[cfg(test)]
mod tests;
mod text;

use std::{collections::VecDeque, path::Path, rc::Rc, time::Duration};

use futures_util::future::LocalBoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};
use shared::{
    accounts::messengers::SLACK_COMMAND,
    types::{MessengerProblem, Secret},
};
use tokio::{sync::oneshot, task::spawn_local, time::sleep};

use self::text::{escaped, raw_text, rich_text, unescaped};
use super::{
    bots::talk::COMMANDS,
    chat::{
        Account, Asked, Body, Button, ButtonTone, ChatError, ChatFile, ChatMessage, Ears, Filled, Form, Id, Identity, Limits, Outgoing, Press, Replied, Sent, Transport, file_name,
        read_within, with_retry,
    },
    outside::{Call, Outside, Socket, before_retry, is_on},
    telegram::numbered,
};
use crate::base::{
    json,
    text::{len, slice, trim},
};

const API: &str = "https://slack.com/api";
/// Slack takes more, but folds a long message.
const MAX_TEXT: usize = 3000;
const PIECE: usize = 2800;
/// Of the text of a notification.
const MAX_NOTICE: i64 = 300;
const MAX_SEND: u64 = 50 * 1024 * 1024;
const MAX_FIELDS: usize = 20;
/// Slack's limit for the title and the buttons of a form.
const MAX_LABEL: i64 = 24;
const SHARE_TRIES: usize = 8;
/// Slack sends again what it believes was not heard.
const KEPT_EVENTS: usize = 500;

const WRONG_TOKEN: [&str; 8] = ["invalid_auth", "not_authed", "account_inactive", "token_revoked", "token_expired", "not_allowed_token_type", "missing_scope", "no_permission"];
const CHAT_CLOSED: [&str; 6] = ["channel_not_found", "is_archived", "not_in_channel", "messages_tab_disabled", "user_disabled", "restricted_action"];

#[derive(Deserialize)]
struct SlackFile {
    name: Option<String>,
    url_private_download: Option<String>,
    subtype: Option<String>,
    mode: Option<String>,
}

#[derive(Deserialize)]
struct SlackEvent {
    #[serde(rename = "type")]
    kind: String,
    subtype: Option<String>,
    channel_type: Option<String>,
    channel: Option<String>,
    bot_id: Option<String>,
    #[serde(default)]
    text: String,
    ts: Option<String>,
    thread_ts: Option<String>,
    #[serde(default)]
    files: Vec<SlackFile>,
}

fn is_socket(url: &str) -> bool {
    is_on(url, "wss", "slack.com")
}

fn is_file(url: &str) -> bool {
    is_on(url, "https", "files.slack.com")
}

fn plain(text: &str, max: i64) -> Value {
    json!({ "type": "plain_text", "text": slice(text, 0, Some(max)), "emoji": false })
}

fn blocks(body: Body<'_>, buttons: &[Vec<Button>]) -> Value {
    let said = if body.raw { raw_text(body.text, body.note) } else { rich_text(&body.whole()) };
    let button = |(at, button): (usize, &Button)| {
        let mut element = json!({ "type": "button", "action_id": format!("button-{at}"), "value": button.callback_data, "text": plain(&button.text, 75) });
        match button.tone() {
            ButtonTone::Yes | ButtonTone::Send => element["style"] = json!("primary"),
            ButtonTone::No => element["style"] = json!("danger"),
            ButtonTone::Choice => {}
        }
        element
    };
    let elements: Vec<Value> = buttons.iter().flatten().take(25).enumerate().map(button).collect();
    if elements.is_empty() { json!([said]) } else { json!([said, { "type": "actions", "elements": elements }]) }
}

fn message_fields(chat: &Id, body: Body<'_>, buttons: &[Vec<Button>]) -> Value {
    let notice = escaped(&slice(&body.whole(), 0, Some(MAX_NOTICE)));
    json!({ "channel": chat, "text": notice, "blocks": blocks(body, buttons), "unfurl_links": false, "unfurl_media": false })
}

fn read(event: SlackEvent) -> Option<ChatMessage> {
    let private = event.kind == "message" && event.channel_type.as_deref() == Some("im");
    if !private || event.bot_id.is_some() || event.subtype.as_deref().is_some_and(|subtype| subtype != "file_share") {
        return None;
    }
    let thread = event.thread_ts.as_deref().and_then(Id::text);
    let file = |file: SlackFile| {
        let source = file.url_private_download.filter(|_| file.mode.as_deref() != Some("external"))?;
        Some(ChatFile { name: file.name.unwrap_or_else(|| "file".to_owned()), source, voice: file.subtype.as_deref() == Some("slack_audio") })
    };
    Some(ChatMessage {
        chat: Id::text(&event.channel?)?,
        private: true,
        id: Some(Id::text(&event.ts?)?),
        // an answer in the main chat, or in the thread it was asked in
        answer_to: thread.clone(),
        text: unescaped(&event.text),
        files: event.files.into_iter().filter_map(file).collect(),
        reply_to: thread.map(|id| Replied { id, text: String::new() }),
    })
}

/// The API over [`Outside`].
#[derive(Clone)]
struct Api(Rc<dyn Outside>);

impl Api {
    /// A method, its fields as a form: a text as it is, anything else as JSON.
    async fn call(&self, token: &Secret, method: &str, fields: &Value) -> Result<Value, ChatError> {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        for (name, value) in json::as_json(fields) {
            match value {
                Value::Null => {}
                Value::String(text) => drop(form.append_pair(name, text)),
                value => drop(form.append_pair(name, &json::stringify(value))),
            }
        }
        let body = form.finish().into_bytes();
        with_retry(async || {
            let headers = vec![("authorization", format!("Bearer {}", token.expose())), ("content-type", "application/x-www-form-urlencoded".to_owned())];
            let reply = self.0.call(Call { method: "POST", url: format!("{API}/{method}"), headers, body: body.clone() }).await?;
            let said = reply.json();
            if said["ok"] == true {
                return Ok(said);
            }
            let reason = said["error"].as_str().map_or_else(|| format!("Slack answered {}", reply.status), str::to_owned);
            let code = match reply.status {
                _ if WRONG_TOKEN.contains(&reason.as_str()) => 401,
                _ if CHAT_CLOSED.contains(&reason.as_str()) => 403,
                200 => 400,
                status => status.into(),
            };
            Err(ChatError { code, description: reason, retry_after: (reply.status == 429).then(|| reply.retry_after.unwrap_or(1.0)) })
        })
        .await
    }
}

/// The eyes put on a message while it is being answered, taken off when dropped.
struct Eyes(#[allow(dead_code)] oneshot::Sender<()>);

impl Eyes {
    fn on(api: Api, token: Secret, reaction: Value) -> Self {
        let (keep, done) = oneshot::channel::<()>();
        spawn_local(async move {
            if api.call(&token, "reactions.add", &reaction).await.is_ok() {
                let _ = done.await;
                let _ = api.call(&token, "reactions.remove", &reaction).await;
            }
        });
        Self(keep)
    }
}

pub struct Slack {
    api: Api,
}

impl Slack {
    pub fn new(outside: Rc<dyn Outside>) -> Self {
        Self { api: Api(outside) }
    }

    /// The message a file came in: Slack says it a little after the file is there, and never when it is slow.
    async fn shared(&self, token: &Secret, chat: &Id, file: &str) -> Option<Id> {
        for _ in 0..SHARE_TRIES {
            let found = self.api.call(token, "files.info", &json!({ "file": file })).await.unwrap_or_default();
            let shares = json::as_json(&found["file"]["shares"]).values().find_map(|channels| channels[chat.to_string()][0]["ts"].as_str().and_then(Id::text));
            if shares.is_some() {
                return shares;
            }
            sleep(Duration::from_millis(500)).await;
        }
        None
    }

    async fn upload(&self, account: &Account, chat: &Id, bytes: Vec<u8>, name: &str, caption: &str) -> Result<Sent, ChatError> {
        let token = &account.token;
        let place = self.api.call(token, "files.getUploadURLExternal", &json!({ "filename": name, "length": bytes.len() })).await?;
        let (address, file) = (place["upload_url"].as_str().unwrap_or_default(), place["file_id"].as_str().unwrap_or_default());
        if !is_file(address) {
            return Err(ChatError::new(0, "unexpected upload address"));
        }
        let headers = vec![("content-type", "application/octet-stream".to_owned())];
        let reply = self.api.0.call(Call { method: "POST", url: address.to_owned(), headers, body: bytes }).await?;
        if !reply.ok() {
            return Err(ChatError::new(reply.status.into(), "Slack did not take the file"));
        }
        let mut fields = json!({ "files": [{ "id": file, "title": name }], "channel_id": chat });
        if !caption.is_empty() {
            fields["initial_comment"] = json!(escaped(caption));
        }
        self.api.call(token, "files.completeUploadExternal", &fields).await?;
        Ok(Sent { id: self.shared(token, chat, file).await, chat: chat.clone() })
    }

    /// Who the bot is, and the address of a socket for it: both keys are needed.
    async fn connection(&self, account: &Account) -> Result<(Identity, String), ChatError> {
        let me = self.api.call(&account.token, "auth.test", &json!({})).await?;
        let app_token = account.app_token.as_ref().ok_or_else(|| ChatError::new(401, "no app-level key"))?;
        let opened = self.api.call(app_token, "apps.connections.open", &json!({})).await?;
        let url = opened["url"].as_str().filter(|url| is_socket(url)).ok_or_else(|| ChatError::new(0, "unexpected socket"))?;
        // xapp-1-<app>-…: its id, which is no secret
        let app = app_token.expose().split('-').nth(2).filter(|app| app.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())).unwrap_or_default();
        let chat = format!("https://slack.com/app_redirect?app={app}&team={}", me["team_id"].as_str().unwrap_or_default());
        Ok((Identity { username: me["user"].as_str().unwrap_or_default().to_owned(), install: None, chat: Some(chat) }, url.to_owned()))
    }

    async fn read_socket(&self, account: Account, ears: &dyn Ears) {
        let mut heard = VecDeque::new();
        let mut failures = 0;
        loop {
            let (identity, url) = match self.connection(&account).await {
                Ok(connection) => connection,
                Err(error) => {
                    failures += 1;
                    let (problem, wait) = if error.code == 401 { (MessengerProblem::Token, Duration::from_secs(60)) } else { (MessengerProblem::Network, before_retry(failures)) };
                    ears.problem(Some(problem));
                    sleep(wait).await;
                    continue;
                }
            };
            let ready = match self.api.0.open(url).await {
                Some(socket) => converse(socket, identity, &mut heard, ears).await,
                None => false,
            };
            if ready {
                failures = 0;
                sleep(Duration::from_secs(1)).await;
                continue;
            }
            failures += 1;
            if failures > 1 {
                ears.problem(Some(MessengerProblem::Network));
            }
            sleep(before_retry(failures)).await;
        }
    }
}

/// One connection, until it ends; whether it had worked. `heard`: the events already taken, which Slack may send again.
async fn converse(mut socket: Socket, identity: Identity, heard: &mut VecDeque<String>, ears: &dyn Ears) -> bool {
    let mut identity = Some(identity);
    loop {
        let Ok(message) = socket.next().await else { return identity.is_none() };
        match message["type"].as_str() {
            Some("hello") => {
                if let Some(identity) = identity.take() {
                    ears.identity(identity);
                }
                ears.problem(None);
                continue;
            }
            Some("disconnect") => return identity.is_none(),
            _ => {}
        }
        // each is acknowledged at once, or Slack sends it again
        let Some(envelope) = message["envelope_id"].as_str() else { continue };
        socket.send(json!({ "envelope_id": envelope }));
        let payload = &message["payload"];
        let id = payload["event_id"].as_str().unwrap_or(envelope);
        if heard.iter().any(|each| each == id) {
            continue;
        }
        heard.push_back(id.to_owned());
        if heard.len() > KEPT_EVENTS {
            heard.pop_front();
        }
        match message["type"].as_str() {
            Some("events_api") => match serde_json::from_value(payload["event"].clone()) {
                Ok(event) => {
                    if let Some(message) = read(event) {
                        ears.message(message);
                    }
                }
                // said without what it holds, which may be keys
                Err(_) => ears.log("messengers: cannot read a message", None),
            },
            Some("slash_commands") if payload["command"] == SLACK_COMMAND => on_command(payload, ears),
            // it goes on by itself while the next ones come
            Some("interactive") => drop(interacted(payload, ears)),
            _ => {}
        }
    }
}

/// `/snowkite run nightly`, from the linked chat: one of the bot's commands, or plain words.
fn on_command(payload: &Value, ears: &dyn Ears) {
    let Some(chat) = payload["channel_id"].as_str().and_then(Id::text).filter(|chat| ears.chat().as_ref() == Some(chat)) else { return };
    let words = unescaped(payload["text"].as_str().unwrap_or_default());
    let words = trim(&words);
    let first = words.split(char::is_whitespace).next().unwrap_or_default().to_lowercase();
    let text = match words {
        "" => "/help".to_owned(),
        words if COMMANDS.contains(&first.as_str()) => format!("/{words}"),
        words => words.to_owned(),
    };
    ears.message(ChatMessage { chat, private: true, id: None, answer_to: None, text, files: Vec::new(), reply_to: None });
}

/// A button pressed or a form filled in.
fn interacted(payload: &Value, ears: &dyn Ears) -> Option<LocalBoxFuture<'static, ()>> {
    let user = &payload["user"]["id"];
    match payload["type"].as_str() {
        Some("block_actions") => {
            let channel = &payload["channel"]["id"];
            let id = |value: &Value| value.as_str().and_then(Id::text);
            Some(ears.press(Press {
                chat: id(channel),
                message: id(&payload["message"]["ts"]),
                data: payload["actions"][0]["value"].as_str().unwrap_or_default().to_owned(),
                handle: json!({ "channel": channel, "user": user, "trigger": payload["trigger_id"] }),
            }))
        }
        Some("view_submission") => {
            let view = &payload["view"];
            let about = json::parse(view["private_metadata"].as_str()?)?;
            let values = json::as_json(&view["state"]["values"]);
            // named by their place
            let fields = (0..values.len()).filter_map(|at| values.get(&at.to_string()));
            Some(ears.form(Filled {
                chat: about["channel"].as_str().and_then(Id::text)?,
                data: about["data"].as_str()?.to_owned(),
                values: fields.map(|field| Secret::from(field["value"]["value"].as_str().unwrap_or_default().to_owned())).collect(),
                handle: json!({ "channel": about["channel"], "user": user }),
            }))
        }
        _ => None,
    }
}

impl Transport for Slack {
    fn limits(&self) -> Limits {
        Limits { piece: PIECE, caption: 1500, gap: Duration::from_secs(1), fields: Some(MAX_FIELDS), command: "/snowkite " }
    }

    fn fits(&self, body: Body<'_>) -> bool {
        len(&body.whole()) <= MAX_TEXT
    }

    fn pieces(&self, text: &str, _raw: bool) -> Vec<String> {
        if len(text) <= MAX_TEXT { vec![text.to_owned()] } else { numbered(text, PIECE) }
    }

    fn listen<'a>(&'a self, account: Account, ears: &'a dyn Ears) -> LocalBoxFuture<'a, ()> {
        Box::pin(self.read_socket(account, ears))
    }

    fn send<'a>(&'a self, account: &'a Account, chat: &'a Id, message: Outgoing<'a>) -> Asked<'a, Sent> {
        Box::pin(async move {
            let mut fields = message_fields(chat, message.body, message.buttons);
            fields["thread_ts"] = json!(message.reply_to);
            let sent = self.api.call(&account.token, "chat.postMessage", &fields).await?;
            let id = |name: &str| sent[name].as_str().and_then(Id::text);
            Ok(Sent { id: id("ts"), chat: id("channel").unwrap_or_else(|| chat.clone()) })
        })
    }

    fn edit<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()> {
        Box::pin(async move {
            let mut fields = message_fields(chat, body, buttons);
            fields["ts"] = json!(message);
            self.api.call(&account.token, "chat.update", &fields).await.map(drop)
        })
    }

    fn edit_buttons<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()> {
        self.edit(account, chat, message, body, buttons)
    }

    fn remove<'a>(&'a self, _account: &'a Account, _chat: &'a Id, _message: &'a Id) -> Asked<'a, ()> {
        Box::pin(std::future::ready(Err(ChatError::new(400, "a bot cannot delete a message of the user"))))
    }

    fn send_file<'a>(&'a self, account: &'a Account, chat: &'a Id, file: &'a Path, caption: &'a str) -> Asked<'a, Sent> {
        Box::pin(async move { self.upload(account, chat, read_within(file, MAX_SEND).await?, &file_name(file), caption).await })
    }

    fn send_text<'a>(&'a self, account: &'a Account, chat: &'a Id, name: &'a str, text: &'a str) -> Asked<'a, Sent> {
        Box::pin(self.upload(account, chat, text.as_bytes().to_vec(), name, ""))
    }

    fn download<'a>(&'a self, account: &'a Account, source: &'a str) -> Asked<'a, Vec<u8>> {
        Box::pin(async move {
            // the key goes with it: to Slack's files and nowhere else
            if !is_file(source) {
                return Err(ChatError::new(400, "not a file of Slack"));
            }
            let headers = vec![("authorization", format!("Bearer {}", account.token.expose()))];
            let reply = self.api.0.call(Call { method: "GET", url: source.to_owned(), headers, ..Call::default() }).await?;
            if reply.ok() { Ok(reply.body) } else { Err(ChatError::new(reply.status.into(), "Slack did not give the file")) }
        })
    }

    fn busy<'a>(&'a self, account: &'a Account, chat: &'a Id, message: Option<&'a Id>) -> LocalBoxFuture<'a, ()> {
        Box::pin(async move {
            let _eyes = message.map(|message| Eyes::on(self.api.clone(), account.token.clone(), json!({ "channel": chat, "timestamp": message, "name": "eyes" })));
            std::future::pending().await
        })
    }

    fn acknowledge<'a>(&'a self, account: &'a Account, handle: &'a Value, text: Option<&'a str>) -> Asked<'a, ()> {
        Box::pin(async move {
            // the press itself was acknowledged with its envelope
            let Some(text) = text else { return Ok(()) };
            let fields = json!({ "channel": handle["channel"], "user": handle["user"], "text": escaped(text) });
            self.api.call(&account.token, "chat.postEphemeral", &fields).await.map(drop)
        })
    }

    fn open_form<'a>(&'a self, account: &'a Account, handle: &'a Value, form: Form<'a>) -> Asked<'a, ()> {
        Box::pin(async move {
            let field = |(at, name): (usize, &String)| json!({ "type": "input", "block_id": at.to_string(), "label": plain(name, 2000), "element": { "type": "plain_text_input", "action_id": "value" } });
            let view = json!({
                "type": "modal",
                "title": plain(form.title, MAX_LABEL),
                "submit": plain(form.submit, MAX_LABEL),
                "close": plain(form.cancel, MAX_LABEL),
                "private_metadata": json::stringify(&json!({ "channel": handle["channel"], "data": form.data })),
                "blocks": form.fields.iter().enumerate().map(field).collect::<Vec<_>>(),
            });
            self.api.call(&account.token, "views.open", &json!({ "trigger_id": handle["trigger"], "view": view })).await.map(drop)
        })
    }
}
