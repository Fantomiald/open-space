//! What the bots ask of a chat app, whichever it is: Telegram, Discord and Slack each answer it their way.

use std::{fmt, path::Path, time::Duration};

use futures_util::future::LocalBoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared::types::{MessengerProblem, Secret};
use tokio::time::sleep;

/// A chat or a message: a number for Telegram, a text for the others (a Discord one does not fit in a JSON number).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Id {
    Number(i64),
    Text(String),
}

impl Id {
    pub fn text(id: &str) -> Option<Self> {
        (!id.is_empty()).then(|| Self::Text(id.to_owned()))
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(id) => id.fmt(f),
            Self::Text(id) => f.write_str(id),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Account {
    pub token: Secret,
    /// the second key of a Slack app
    pub app_token: Option<Secret>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Button {
    pub text: String,
    pub callback_data: String,
}

/// What a button is to who presses it, by the data it carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ButtonTone {
    Yes,
    No,
    Send,
    Choice,
}

impl Button {
    pub fn tone(&self) -> ButtonTone {
        let mut parts = self.callback_data.split(':');
        match (parts.next(), parts.nth(1)) {
            (Some("v" | "k"), _) => ButtonTone::Send,
            (Some("p"), Some("allow")) | (Some("g"), Some("go")) => ButtonTone::Yes,
            (Some("p"), Some("deny")) => ButtonTone::No,
            _ => ButtonTone::Choice,
        }
    }
}

/// A text to write; `raw`: as it is, a title on its first line; `note`: how it was answered, under it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Body<'a> {
    pub text: &'a str,
    pub raw: bool,
    pub note: Option<&'a str>,
}

impl<'a> Body<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, ..Self::default() }
    }

    pub fn raw(text: &'a str, raw: bool) -> Self {
        Self { text, raw, note: None }
    }

    /// The text and its note.
    pub fn whole(&self) -> String {
        self.note.map_or_else(|| self.text.to_owned(), |note| format!("{}\n\n{note}", self.text))
    }
}

/// A message to send, in reply to another when `reply_to`.
#[derive(Clone, Copy)]
pub struct Outgoing<'a> {
    pub body: Body<'a>,
    pub buttons: &'a [Vec<Button>],
    pub reply_to: Option<&'a Id>,
}

/// A message that went; `id`: None when the app does not say it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    pub id: Option<Id>,
    pub chat: Id,
}

/// A file someone sent; `source`: what [`Transport::download`] takes.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatFile {
    pub name: String,
    pub source: String,
    pub voice: bool,
}

#[derive(Clone)]
pub struct Replied {
    pub id: Id,
    /// "" when the app does not say it
    pub text: String,
}

// no Debug: a reply may hold keys
#[derive(Clone)]
pub struct ChatMessage {
    pub chat: Id,
    /// a chat with the bot alone, the only kind that is linked
    pub private: bool,
    /// None: a command the app keeps out of the chat
    pub id: Option<Id>,
    /// what the bot's answer replies to
    pub answer_to: Option<Id>,
    pub text: String,
    pub files: Vec<ChatFile>,
    pub reply_to: Option<Replied>,
}

/// A button pressed; `handle`: what the app wants back in the answer to the press.
#[derive(Clone)]
pub struct Press {
    pub chat: Option<Id>,
    pub message: Option<Id>,
    pub data: String,
    pub handle: Value,
}

/// A form filled in; `data`: the button's that opened it.
pub struct Filled {
    pub chat: Id,
    pub data: String,
    pub values: Vec<Secret>,
    pub handle: Value,
}

/// A form to fill in: a line for each field.
#[derive(Clone, Copy)]
pub struct Form<'a> {
    pub title: &'a str,
    pub submit: &'a str,
    pub cancel: &'a str,
    pub data: &'a str,
    pub fields: &'a [String],
}

/// What the app says of the bot; `install`: where it is added to a server, `chat`: where its private chat opens.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Identity {
    pub username: String,
    pub install: Option<String>,
    pub chat: Option<String>,
}

/// Who hears of what comes from the app.
pub trait Ears {
    fn identity(&self, identity: Identity);
    fn problem(&self, problem: Option<MessengerProblem>);
    fn message(&self, message: ChatMessage);
    /// done once the press is answered; dropped, it goes on by itself
    fn press(&self, press: Press) -> LocalBoxFuture<'static, ()>;
    fn form(&self, filled: Filled) -> LocalBoxFuture<'static, ()>;
    /// the linked chat
    fn chat(&self) -> Option<Id>;
    fn log(&self, message: &str, error: Option<&str>);
}

/// A call that did not work: `code` 401 for a wrong token, 403 when the chat refuses the bot, 409 when another program
/// reads the same bot, 413 for a file too large, 0 when the app gave no answer. It never holds a key of the bot.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatError {
    pub code: i64,
    pub description: String,
    pub retry_after: Option<f64>,
}

impl ChatError {
    pub fn new(code: i64, description: impl Into<String>) -> Self {
        Self { code, description: description.into(), retry_after: None }
    }

    pub fn too_large() -> Self {
        Self::new(413, "file too large")
    }
}

impl fmt::Display for ChatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.description)
    }
}

impl std::error::Error for ChatError {}

const MAX_RETRIES: u32 = 3;
const MAX_RETRY_SECONDS: f64 = 60.0;

/// Calls again after the wait the app asks for when it says too many requests.
pub async fn with_retry<T>(call: impl AsyncFn() -> Result<T, ChatError>) -> Result<T, ChatError> {
    let mut attempt = 0;
    loop {
        let error = match call().await {
            Ok(result) => return Ok(result),
            Err(error) => error,
        };
        match error.retry_after {
            Some(wait) if wait <= MAX_RETRY_SECONDS && attempt < MAX_RETRIES => sleep(Duration::from_secs_f64(wait.max(0.0))).await,
            _ => return Err(error),
        }
        attempt += 1;
    }
}

/// A value of a form, its line breaks as a browser and Node send them.
fn form_lines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n")
}

/// A form with a file: its content type and its bytes.
pub fn multipart(fields: &[(&str, &str)], field: &str, name: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("----snowkite-{}", crate::base::random_hex(16));
    let mut form = Vec::with_capacity(bytes.len() + 1024);
    let mut part = |disposition: &str, content: &[u8]| {
        form.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; {disposition}\r\n\r\n").as_bytes());
        form.extend_from_slice(content);
        form.extend_from_slice(b"\r\n");
    };
    for (field, value) in fields {
        part(&format!("name=\"{field}\""), form_lines(value).as_bytes());
    }
    let name = name.replace('\n', "%0A").replace('\r', "%0D").replace('"', "%22");
    part(&format!("name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream"), bytes);
    form.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), form)
}

/// A file of the disk, unless it is larger than `limit`.
pub async fn read_within(file: &Path, limit: u64) -> Result<Vec<u8>, ChatError> {
    let unreadable = |error: std::io::Error| ChatError::new(0, error.to_string());
    if tokio::fs::metadata(file).await.map_err(unreadable)?.len() > limit {
        return Err(ChatError::too_large());
    }
    tokio::fs::read(file).await.map_err(unreadable)
}

pub fn file_name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What an app takes. Lengths are in UTF-16 units.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// the most of a numbered message of a long text
    pub piece: usize,
    pub caption: usize,
    /// between two messages to one chat
    pub gap: Duration,
    /// the fields of a form; None: no form, and the bot deletes the replies that hold keys
    pub fields: Option<usize>,
    /// what a command is typed after
    pub command: &'static str,
}

pub type Asked<'a, T> = LocalBoxFuture<'a, Result<T, ChatError>>;

/// A chat app. A call is given up by dropping it.
pub trait Transport {
    fn limits(&self) -> Limits;
    /// whether one message holds it
    fn fits(&self, body: Body<'_>) -> bool;
    /// the messages a text takes: itself when one holds it, else numbered ones
    fn pieces(&self, text: &str, raw: bool) -> Vec<String>;
    /// reads the bot for as long as it is polled
    fn listen<'a>(&'a self, account: Account, ears: &'a dyn Ears) -> LocalBoxFuture<'a, ()>;
    fn send<'a>(&'a self, account: &'a Account, chat: &'a Id, message: Outgoing<'a>) -> Asked<'a, Sent>;
    /// writes a message again, with these buttons only
    fn edit<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()>;
    /// changes the buttons of a message; `body`: what it says already
    fn edit_buttons<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()>;
    /// deletes a message of the user
    fn remove<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id) -> Asked<'a, ()>;
    fn send_file<'a>(&'a self, account: &'a Account, chat: &'a Id, file: &'a Path, caption: &'a str) -> Asked<'a, Sent>;
    /// a text, as a file
    fn send_text<'a>(&'a self, account: &'a Account, chat: &'a Id, name: &'a str, text: &'a str) -> Asked<'a, Sent>;
    fn download<'a>(&'a self, account: &'a Account, source: &'a str) -> Asked<'a, Vec<u8>>;
    /// shows that an answer to `message` is being written for as long as it is polled: it never ends
    fn busy<'a>(&'a self, account: &'a Account, chat: &'a Id, message: Option<&'a Id>) -> LocalBoxFuture<'a, ()>;
    /// answers a press or a form, with something only its user reads
    fn acknowledge<'a>(&'a self, account: &'a Account, handle: &'a Value, text: Option<&'a str>) -> Asked<'a, ()>;
    /// answers a press with a form
    fn open_form<'a>(&'a self, account: &'a Account, handle: &'a Value, form: Form<'a>) -> Asked<'a, ()>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_id_reads_as_the_app_gives_it() {
        let read = |raw: Value| serde_json::from_value::<Id>(raw).unwrap();
        assert_eq!(read(json!(42)), Id::Number(42));
        // over 2^53: JavaScript would have lost its end
        assert_eq!(read(json!("1183746192837465192")).to_string(), "1183746192837465192");
        assert_eq!(serde_json::to_value([Id::Number(-1), Id::Text("1.2".to_owned())]).unwrap(), json!([-1, "1.2"]));
        assert_eq!(Id::text(""), None);
    }

    #[test]
    fn a_button_says_what_it_is_by_its_data() {
        let tone = |data: &str| Button { text: String::new(), callback_data: data.to_owned() }.tone();
        assert_eq!([tone("p:x:allow"), tone("g:x:go")], [ButtonTone::Yes; 2]);
        assert_eq!(tone("p:x:deny"), ButtonTone::No);
        assert_eq!([tone("v:x::0"), tone("k:x")], [ButtonTone::Send; 2]);
        assert_eq!([tone("p:x:always"), tone("q:x:0:0"), tone("g:x:no"), tone("")], [ButtonTone::Choice; 4]);
    }
}
