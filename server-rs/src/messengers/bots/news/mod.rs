//! Questions, buttons and news.
//!
//! Not written yet, but for a go's buttons: what `talk` calls into is here.

use std::{cell::RefCell, rc::Rc};

use serde_json::json;

use super::{Choice, Messengers};
use crate::messengers::telegram::TelegramCallback;

impl Messengers {
    /// What changed in the sessions, told to the linked bots. Not written yet: nothing is told.
    pub(super) async fn tell_bots(self: &Rc<Self>) {}

    /// A button pressed. Only a go's for now (`g:`), any other says its request expired.
    pub(super) async fn on_button(self: &Rc<Self>, bot_id: &str, button: TelegramCallback) {
        let data = button.data.clone().unwrap_or_default();
        let mut parts = data.split(':');
        let toast = match (parts.next(), parts.next(), parts.next()) {
            (Some("g"), Some(number), value) => self.answer_go(bot_id, &button, number, value == Some("go")).await,
            _ => Some(crate::i18n::st().messengers.expired),
        };
        let mut body = json!({ "callback_query_id": button.id });
        if let Some(text) = toast {
            body["text"] = json!(text);
        }
        if let Err(error) = self.api(bot_id, "answerCallbackQuery", &body).await {
            self.host.log("messengers: cannot answer a button", Some(&error.description));
        }
    }

    /// Words replied to a question, as its answer. Not written yet: they are not taken.
    pub(super) async fn answer_question(self: &Rc<Self>, _bot_id: &str, _number: &str, _choice: Rc<RefCell<Choice>>, _answer: String) -> Result<bool, String> {
        Ok(false)
    }
}
