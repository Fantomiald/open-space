//! Telegram as the bots reach any chat app.

use std::{path::Path, time::Duration};

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::MessengerProblem;
use tokio::time::sleep;

use super::{GAP_MS, MAX_CAPTION, MAX_TEXT, PIECE, POLL_SECONDS, Telegram, TelegramError, TelegramMessage, TelegramUpdate, attached_file, formatted, pieces};
use crate::{
    base::text,
    i18n::st,
    messengers::{
        bots::talk::COMMANDS,
        chat::{Account, Asked, Body, Button, ChatFile, ChatMessage, Ears, Form, Id, Identity, Limits, Outgoing, Press, Replied, Sent, Transport},
    },
};

const TYPING: Duration = Duration::from_secs(4);

/// A text as Telegram takes it.
fn message_body(body: Body<'_>) -> Value {
    let text = body.whole();
    if body.raw { json!({ "text": text }) } else { serde_json::to_value(formatted(&text)).unwrap_or_default() }
}

fn sent(message: TelegramMessage) -> Sent {
    Sent { id: Some(Id::Number(message.message_id)), chat: Id::Number(message.chat.id) }
}

/// A chat this bot has: its id is a number, another kind is no chat of Telegram.
fn number(chat: &Id) -> Result<i64, TelegramError> {
    if let Id::Number(id) = chat { Ok(*id) } else { Err(TelegramError::new(400, "not a Telegram chat")) }
}

fn read(message: TelegramMessage) -> ChatMessage {
    let file = attached_file(&message).map(|attached| ChatFile { name: attached.name, source: attached.file.file_id, voice: message.voice.is_some() });
    let id = Id::Number(message.message_id);
    ChatMessage {
        chat: Id::Number(message.chat.id),
        private: message.chat.kind == "private",
        id: Some(id.clone()),
        answer_to: Some(id),
        text: message.text.or(message.caption).unwrap_or_default(),
        files: file.into_iter().collect(),
        reply_to: message.reply_to_message.map(|replied| Replied { id: Id::Number(replied.message_id), text: replied.text.or(replied.caption).unwrap_or_default() }),
    }
}

impl Telegram {
    /// The bot's name at Telegram, and its commands there. A failure is told by getUpdates.
    async fn introduce(&self, account: &Account, ears: &dyn Ears) {
        let Ok(me) = self.call(&account.token, "getMe", &json!({})).await else { return };
        if let Some(username) = me["username"].as_str().filter(|name| !name.is_empty()) {
            ears.identity(Identity { username: username.to_owned(), ..Identity::default() });
        }
        let words = &st().messengers.commands;
        let commands: Vec<Value> = COMMANDS.iter().map(|command| json!({ "command": command, "description": words.get(command) })).collect();
        // told by getUpdates too
        let _ = self.call(&account.token, "setMyCommands", &json!({ "commands": commands })).await;
    }

    async fn read_updates(&self, account: Account, ears: &dyn Ears) {
        self.introduce(&account, ears).await;
        let mut offset = 0;
        loop {
            let asked = json!({ "offset": offset, "timeout": POLL_SECONDS, "allowed_updates": ["message", "channel_post", "callback_query"] });
            // an answer that is no list waits like no answer: asked again at once, it would be hammered
            let updates = self.call(&account.token, "getUpdates", &asked).await.and_then(|answered| match answered {
                Value::Array(updates) => Ok(updates),
                _ => Err(TelegramError::new(0, "Telegram answered something else than a list")),
            });
            match updates {
                Ok(updates) => {
                    ears.problem(None);
                    for update in updates {
                        offset = update["update_id"].as_i64().map_or(offset, |id| id + 1);
                        take(update, ears).await;
                    }
                }
                Err(error) => {
                    let (problem, wait) = match error.code {
                        401 => (MessengerProblem::Token, 60),
                        409 => (MessengerProblem::Elsewhere, 5),
                        _ => (MessengerProblem::Network, 5),
                    };
                    ears.problem(Some(problem));
                    sleep(Duration::from_secs(wait)).await;
                }
            }
        }
    }
}

/// A button is answered before the next update is taken.
async fn take(update: Value, ears: &dyn Ears) {
    // one that cannot be read is left: said without what it holds, which may be keys
    let Ok(update) = serde_json::from_value::<TelegramUpdate>(update) else {
        ears.log("messengers: cannot read a message", None);
        return;
    };
    if let Some(button) = update.callback_query {
        let (message, chat) = button.message.map(|message| (Id::Number(message.message_id), Id::Number(message.chat.id))).unzip();
        ears.press(Press { chat, message, data: button.data.unwrap_or_default(), handle: json!(button.id) }).await;
    } else if let Some(message) = update.message.or(update.channel_post) {
        ears.message(read(message));
    }
}

impl Transport for Telegram {
    fn limits(&self) -> Limits {
        Limits { piece: PIECE, caption: MAX_CAPTION, gap: Duration::from_millis(GAP_MS), fields: None, command: "/" }
    }

    fn fits(&self, body: Body<'_>) -> bool {
        text::len(&body.whole()) <= MAX_TEXT
    }

    fn pieces(&self, text: &str, _raw: bool) -> Vec<String> {
        pieces(text)
    }

    fn listen<'a>(&'a self, account: Account, ears: &'a dyn Ears) -> LocalBoxFuture<'a, ()> {
        Box::pin(self.read_updates(account, ears))
    }

    fn send<'a>(&'a self, account: &'a Account, chat: &'a Id, message: Outgoing<'a>) -> Asked<'a, Sent> {
        Box::pin(async move {
            let mut body = message_body(message.body);
            body["chat_id"] = json!(chat);
            if !message.buttons.is_empty() {
                body["reply_markup"] = json!({ "inline_keyboard": message.buttons });
            }
            if let Some(to) = message.reply_to {
                body["reply_parameters"] = json!({ "message_id": to, "allow_sending_without_reply": true });
            }
            let answered = self.call(&account.token, "sendMessage", &body).await?;
            serde_json::from_value(answered).map(sent).map_err(|_| TelegramError::new(0, "Telegram answered something else than a message"))
        })
    }

    fn edit<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()> {
        Box::pin(async move {
            let mut body = message_body(body);
            body["chat_id"] = json!(chat);
            body["message_id"] = json!(message);
            if !buttons.is_empty() {
                body["reply_markup"] = json!({ "inline_keyboard": buttons });
            }
            self.call(&account.token, "editMessageText", &body).await.map(drop)
        })
    }

    fn edit_buttons<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id, _body: Body<'a>, buttons: &'a [Vec<Button>]) -> Asked<'a, ()> {
        Box::pin(async move {
            let body = json!({ "chat_id": chat, "message_id": message, "reply_markup": { "inline_keyboard": buttons } });
            self.call(&account.token, "editMessageReplyMarkup", &body).await.map(drop)
        })
    }

    fn remove<'a>(&'a self, account: &'a Account, chat: &'a Id, message: &'a Id) -> Asked<'a, ()> {
        Box::pin(async move { self.call(&account.token, "deleteMessage", &json!({ "chat_id": chat, "message_id": message })).await.map(drop) })
    }

    fn send_file<'a>(&'a self, account: &'a Account, chat: &'a Id, file: &'a Path, caption: &'a str) -> Asked<'a, Sent> {
        Box::pin(async move { Telegram::send_file(self, &account.token, number(chat)?, file, caption, None).await.map(sent) })
    }

    fn send_text<'a>(&'a self, account: &'a Account, chat: &'a Id, name: &'a str, text: &'a str) -> Asked<'a, Sent> {
        Box::pin(async move { Telegram::send_text(self, &account.token, number(chat)?, name, text, "", None).await.map(sent) })
    }

    fn download<'a>(&'a self, account: &'a Account, source: &'a str) -> Asked<'a, Vec<u8>> {
        Box::pin(Telegram::download(self, &account.token, source))
    }

    fn busy<'a>(&'a self, account: &'a Account, chat: &'a Id, _message: Option<&'a Id>) -> LocalBoxFuture<'a, ()> {
        Box::pin(async move {
            loop {
                let _ = self.call(&account.token, "sendChatAction", &json!({ "chat_id": chat, "action": "typing" })).await;
                sleep(TYPING).await;
            }
        })
    }

    fn acknowledge<'a>(&'a self, account: &'a Account, handle: &'a Value, text: Option<&'a str>) -> Asked<'a, ()> {
        Box::pin(async move {
            let mut body = json!({ "callback_query_id": handle });
            if let Some(said) = text {
                body["text"] = json!(said);
            }
            self.call(&account.token, "answerCallbackQuery", &body).await.map(drop)
        })
    }

    fn open_form<'a>(&'a self, _account: &'a Account, _handle: &'a Value, _form: Form<'a>) -> Asked<'a, ()> {
        Box::pin(std::future::ready(Err(TelegramError::new(400, "Telegram has no form"))))
    }
}
