//! Telegram, voice and media helpers: as much of Telegram's Bot API as the bots need, one of the two outgoing connections
//! of Snowkite, to api.telegram.org only and only once the user added a bot. Long polling (getUpdates) brings the messages,
//! so no public address nor tunnel is needed.

mod text;
pub mod voice;
mod wire;

use std::{path::Path, rc::Rc, time::Duration};

use bytes::Bytes;
use hyper::StatusCode;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde_json::{Value, json};
use shared::types::Secret;

use crate::base::json;

pub use text::{Entity, Formatted, formatted, parse_command, pieces, split};
pub use wire::{Https, Request, Response, Wire};

/// How long a getUpdates waits for a message before answering empty, in seconds.
pub const POLL_SECONDS: u32 = 30;
/// Telegram's limit for a message's text.
pub const MAX_TEXT: usize = 4096;
/// A numbered message of a long text: under MAX_TEXT so that the last piece keeps room for what was decided, and the header fits.
pub const PIECE: usize = 3800;
/// Between two messages to one chat: Telegram advises one per second (core.telegram.org/bots/faq).
pub const GAP_MS: u64 = 1000;
/// Telegram's limit for a caption.
pub const MAX_CAPTION: usize = 1024;
/// What a bot can download from Telegram.
pub const MAX_DOWNLOAD: u64 = 20 * 1024 * 1024;
/// What a bot can send as a file.
pub const MAX_SEND: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TelegramFile {
    pub file_id: String,
    pub file_name: Option<String>,
    pub file_size: Option<u64>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Chat {
    pub id: i64,
    /// "private", "group", "supergroup" or "channel"
    #[serde(default, rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct RepliedTo {
    pub message_id: i64,
    pub text: Option<String>,
    pub caption: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TelegramMessage {
    pub message_id: i64,
    #[serde(default)]
    pub chat: Chat,
    pub text: Option<String>,
    pub caption: Option<String>,
    pub photo: Option<Vec<TelegramFile>>,
    pub document: Option<TelegramFile>,
    pub video: Option<TelegramFile>,
    pub audio: Option<TelegramFile>,
    pub voice: Option<TelegramFile>,
    pub reply_to_message: Option<RepliedTo>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct CallbackMessage {
    pub message_id: i64,
    pub chat: Chat,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TelegramCallback {
    pub id: String,
    pub data: Option<String>,
    pub message: Option<CallbackMessage>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TelegramUpdate {
    pub update_id: i64,
    pub message: Option<TelegramMessage>,
    /// what is posted in a channel the bot is in
    pub channel_post: Option<TelegramMessage>,
    pub callback_query: Option<TelegramCallback>,
}

/// A call that did not work: `code` 401 for a wrong token, 403 when the chat refuses the bot, 409 when another program
/// reads the same bot, 0 when Telegram gave no answer. It never holds the bot's token.
#[derive(Debug, Clone, PartialEq)]
pub struct TelegramError {
    pub code: i64,
    pub description: String,
    pub retry_after: Option<f64>,
}

impl TelegramError {
    pub fn new(code: i64, description: impl Into<String>) -> Self {
        Self { code, description: description.into(), retry_after: None }
    }
}

impl std::fmt::Display for TelegramError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.description)
    }
}

impl std::error::Error for TelegramError {}

/// A file a message carries, and the name to keep it under.
#[derive(Debug, Clone, PartialEq)]
pub struct Attached {
    pub file: TelegramFile,
    pub name: String,
}

/// How a file goes: a photo and a video are shown in the chat, anything else is a document.
pub fn send_method(file: &Path) -> (&'static str, &'static str) {
    match file.extension().map(|extension| extension.to_string_lossy().to_lowercase()).as_deref() {
        Some("jpg" | "jpeg" | "png" | "webp") => ("sendPhoto", "photo"),
        Some("mp4" | "mov" | "webm") => ("sendVideo", "video"),
        _ => DOCUMENT,
    }
}

const DOCUMENT: (&str, &str) = ("sendDocument", "document");

/// The file a message carries (the largest size of a photo), if any.
pub fn attached_file(message: &TelegramMessage) -> Option<Attached> {
    let id = message.message_id;
    if let Some(photo) = message.photo.as_ref().and_then(|sizes| sizes.last()) {
        return Some(Attached { file: photo.clone(), name: format!("photo-{id}.jpg") });
    }
    let other = message.document.as_ref().or(message.video.as_ref()).or(message.audio.as_ref()).or(message.voice.as_ref())?;
    let fallback = || if message.voice.is_some() { format!("voice-{id}.ogg") } else { format!("file-{id}") };
    let name = other.file_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(fallback);
    Some(Attached { file: other.clone(), name })
}

const MAX_RETRIES: u32 = 3;
const MAX_RETRY_SECONDS: f64 = 60.0;

fn path(prefix: &str, token: &Secret, rest: &str) -> Secret {
    Secret::from(format!("{prefix}/bot{}/{rest}", token.expose()))
}

fn status_text(status: u16) -> &'static str {
    StatusCode::from_u16(status).ok().and_then(|status| status.canonical_reason()).unwrap_or_default()
}

/// What Telegram answered: the result of the call, or why it refused it.
fn answer(response: Response) -> Result<Value, TelegramError> {
    let mut body = std::str::from_utf8(&response.body).ok().and_then(json::parse).unwrap_or_default();
    if body["ok"] != true {
        return Err(TelegramError {
            code: body["error_code"].as_i64().unwrap_or(response.status.into()),
            description: body["description"].as_str().unwrap_or(status_text(response.status)).to_owned(),
            retry_after: body["parameters"]["retry_after"].as_f64(),
        });
    }
    Ok(body["result"].take())
}

/// A value of a form, its line breaks as a browser and Node send them.
fn form_lines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n")
}

/// The Bot API over a [`Wire`]. A call is given up by dropping it, its wait for `retry_after` included.
#[derive(Clone)]
pub struct Telegram {
    wire: Rc<dyn Wire>,
}

impl Telegram {
    pub fn new(wire: Rc<dyn Wire>) -> Self {
        Self { wire }
    }

    async fn fetch(&self, request: Request) -> Result<Response, TelegramError> {
        self.wire.fetch(request).await.map_err(|why| TelegramError::new(0, why))
    }

    /// Sends a method, and again after the wait Telegram asks for when it says too many requests.
    async fn post(&self, token: &Secret, method: &str, content_type: String, body: Bytes) -> Result<Value, TelegramError> {
        let request = Request { post: true, path: path("", token, method), content_type: Some(content_type), body };
        let mut attempt = 0;
        loop {
            let error = match self.fetch(request.clone()).await.and_then(answer) {
                Ok(result) => return Ok(result),
                Err(error) => error,
            };
            match error.retry_after {
                Some(wait) if wait <= MAX_RETRY_SECONDS && attempt < MAX_RETRIES => tokio::time::sleep(Duration::from_secs_f64(wait.max(0.0))).await,
                _ => return Err(error),
            }
            attempt += 1;
        }
    }

    /// One method of the Bot API with a JSON body.
    pub async fn call(&self, token: &Secret, method: &str, body: &Value) -> Result<Value, TelegramError> {
        self.post(token, method, "application/json".to_owned(), json::stringify(body).into()).await
    }

    /// Sends a file of the disk to a chat.
    pub async fn send_file(&self, token: &Secret, chat: i64, file: &Path, caption: &str, reply_to: Option<i64>) -> Result<TelegramMessage, TelegramError> {
        let unreadable = |error: std::io::Error| TelegramError::new(0, error.to_string());
        if tokio::fs::metadata(file).await.map_err(unreadable)?.len() > MAX_SEND {
            return Err(too_large());
        }
        let bytes = tokio::fs::read(file).await.map_err(unreadable)?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        self.upload(token, chat, send_method(file), &bytes, &name, caption, reply_to).await
    }

    pub async fn send_text(&self, token: &Secret, chat: i64, name: &str, text: &str, caption: &str, reply_to: Option<i64>) -> Result<TelegramMessage, TelegramError> {
        self.upload(token, chat, DOCUMENT, text.as_bytes(), name, caption, reply_to).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn upload(
        &self,
        token: &Secret,
        chat: i64,
        (method, field): (&str, &str),
        bytes: &[u8],
        name: &str,
        caption: &str,
        reply_to: Option<i64>,
    ) -> Result<TelegramMessage, TelegramError> {
        let mut random = [0; 16];
        SystemRandom::new().fill(&mut random).map_err(|_| TelegramError::new(0, "no random bytes"))?;
        let boundary = format!("----snowkite-{:032x}", u128::from_le_bytes(random));
        let mut form = Vec::with_capacity(bytes.len() + 1024);
        let mut part = |disposition: &str, content: &[u8]| {
            form.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; {disposition}\r\n\r\n").as_bytes());
            form.extend_from_slice(content);
            form.extend_from_slice(b"\r\n");
        };
        part("name=\"chat_id\"", chat.to_string().as_bytes());
        if !caption.is_empty() {
            part("name=\"caption\"", form_lines(caption).as_bytes());
        }
        if let Some(message) = reply_to.filter(|&message| message != 0) {
            part("name=\"reply_parameters\"", json::stringify(&json!({ "message_id": message, "allow_sending_without_reply": true })).as_bytes());
        }
        let name = name.replace('\n', "%0A").replace('\r', "%0D").replace('"', "%22");
        part(&format!("name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream"), bytes);
        form.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        let result = self.post(token, method, format!("multipart/form-data; boundary={boundary}"), form.into()).await?;
        serde_json::from_value(result).map_err(|_| TelegramError::new(0, "Telegram answered something else than a message"))
    }

    /// Downloads a file sent to the bot.
    pub async fn download(&self, token: &Secret, file_id: &str) -> Result<Vec<u8>, TelegramError> {
        let found = self.call(token, "getFile", &json!({ "file_id": file_id })).await?;
        let file = found["file_path"].as_str().filter(|file| !file.is_empty());
        let Some(file) = file.filter(|_| found["file_size"].as_u64().unwrap_or(0) <= MAX_DOWNLOAD) else {
            return Err(too_large());
        };
        let response = self.fetch(Request { post: false, path: path("/file", token, file), content_type: None, body: Bytes::new() }).await?;
        if !(200..300).contains(&response.status) {
            return Err(TelegramError::new(response.status.into(), status_text(response.status)));
        }
        Ok(response.body)
    }
}

fn too_large() -> TelegramError {
    TelegramError::new(413, "file too large")
}

#[cfg(test)]
mod tests;
