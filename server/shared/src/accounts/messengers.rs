//! shared/messengers.ts: a chat app (Telegram, Discord or Slack) where the user follows and drives Snowkite from the phone. A bot the
//! user made sends what the sessions wait for, what they finished and the files they send; the user answers, writes to a
//! session, or asks in plain words a small agent that drives Snowkite.

use serde_json::Value;

use super::js;
use crate::lists::js::once;
use crate::types::{FollowMode, MessengerError, MessengerInput, MessengerKind, Secret};

pub const MESSENGER_KINDS: [MessengerKind; 3] = [MessengerKind::Telegram, MessengerKind::Discord, MessengerKind::Slack];
/// The one command of the Slack app, its own commands typed after it.
pub const SLACK_COMMAND: &str = "/snowkite";

pub fn messenger_name(kind: &MessengerKind) -> &'static str {
    match kind {
        MessengerKind::Discord => "Discord",
        MessengerKind::Slack => "Slack",
        _ => "Telegram",
    }
}

/// How the chat hears of a session: everything, nothing, or only what it waits for.
pub const FOLLOW_MODES: [FollowMode; 3] = [FollowMode::Follow, FollowMode::Unfollow, FollowMode::Mute];

pub const MAX_MESSENGERS: usize = 10;
pub const MAX_MESSENGER_NAME: usize = 40;
/// The agent's model by default: quick and cheap, enough to understand a request and call Snowkite's tools.
pub const MESSENGER_MODEL: &str = "haiku";
/// The models its agent switches to when asked (set_model).
pub const MESSENGER_MODELS: [&str; 3] = ["haiku", "sonnet", "opus"];

/// `^[a-z0-9]{8,32}$`
pub fn is_messenger_id(id: &str) -> bool {
    (8..=32).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// The token @BotFather gives: the bot's number, a colon, then its secret. `^\\d{5,16}:[\\w-]{30,80}$`
pub fn is_telegram_token(token: &str) -> bool {
    token.split_once(':').is_some_and(|(bot, secret)| {
        (5..=16).contains(&bot.len()) && bot.bytes().all(|byte| byte.is_ascii_digit()) && (30..=80).contains(&secret.len()) && secret.bytes().all(is_word)
    })
}

/// `^[\\w.[\\]-]{0,80}$`
fn is_model_name(model: &str) -> bool {
    model.len() <= 80 && model.bytes().all(|byte| is_word(byte) || b".[]".contains(&byte))
}

fn is_words(token: &str, length: std::ops::RangeInclusive<usize>) -> bool {
    length.contains(&token.len()) && token.bytes().all(is_word)
}

/// `^[\w-]{20,40}\.[\w-]{5,10}\.[\w-]{20,80}$`
fn is_discord_token(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    matches!(parts[..], [bot, time, secret] if is_words(bot, 20..=40) && is_words(time, 5..=10) && is_words(secret, 20..=80))
}

/// `^<prefix>[\w-]{20,250}$`
fn is_slack_token(token: &str, prefix: &str) -> bool {
    token.strip_prefix(prefix).is_some_and(|secret| is_words(secret, 20..=250))
}

/// The second key of a Slack app, which opens its socket.
pub fn is_slack_app_token(token: &str) -> bool {
    is_slack_token(token, "xapp-")
}

pub fn is_token(kind: &MessengerKind, token: &str) -> bool {
    match kind {
        MessengerKind::Discord => is_discord_token(token),
        MessengerKind::Slack => is_slack_token(token, "xoxb-"),
        _ => is_telegram_token(token),
    }
}

/// A bot's input from the page; `adding`: a token is then required.
pub fn parse_messenger_input(raw: &Value, adding: bool) -> Result<MessengerInput, MessengerError> {
    if !raw.is_object() {
        return Err(MessengerError::Token);
    }
    let kind = match raw.get("kind") {
        None => MessengerKind::Telegram,
        Some(kind) => MESSENGER_KINDS.into_iter().find(|known| kind == known.as_str()).ok_or(MessengerError::Unknown)?,
    };
    let typed = |key| raw.get(key).and_then(Value::as_str).map(js::trim);
    // a bot without a name is called after its app
    let name = js::cut(typed("name").unwrap_or_default(), MAX_MESSENGER_NAME);
    let token = typed("token").filter(|token| !token.is_empty());
    let app_token = typed("appToken").filter(|token| kind == MessengerKind::Slack && !token.is_empty());
    let connecting = adding || token.is_some() || app_token.is_some();
    if connecting && !token.is_some_and(|token| is_token(&kind, token)) {
        return Err(MessengerError::Token);
    }
    if connecting && kind == MessengerKind::Slack && !app_token.is_some_and(is_slack_app_token) {
        return Err(MessengerError::AppToken);
    }
    let model = typed("model").unwrap_or_default();
    if !is_model_name(model) {
        return Err(MessengerError::Model);
    }
    let on = |key| raw.get(key) == Some(&Value::Bool(true));
    Ok(MessengerInput {
        name: if name.is_empty() { messenger_name(&kind).to_owned() } else { name },
        kind: Some(kind),
        token: token.map(|token| Secret::from(token.to_owned())),
        app_token: app_token.map(|token| Secret::from(token.to_owned())),
        all_sessions: on("allSessions"),
        mark_relayed: Some(on("markRelayed")),
        model: model.to_owned(),
    })
}

/// The bots a trigger names, as given: known ids only, without doubles.
pub fn parse_messenger_ids(raw: &Value) -> Option<Vec<String>> {
    let given = raw.as_array().filter(|ids| ids.len() <= MAX_MESSENGERS)?;
    let ids: Option<Vec<String>> = given.iter().map(|id| id.as_str().filter(|id| is_messenger_id(id)).map(str::to_owned)).collect();
    ids.map(once)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::types::MessengerError;

    fn token() -> String {
        format!("123456:{}", "a".repeat(35))
    }

    fn parse(raw: Value, adding: bool) -> Result<Value, MessengerError> {
        parse_messenger_input(&raw, adding).map(|input| {
            let token = input.token.as_ref().map(|token| token.expose().to_owned());
            let mut read = serde_json::to_value(&input).expect("JSON");
            read["token"] = json!(token);
            read
        })
    }

    #[test]
    fn reads_a_bot_as_the_page_sends_it() {
        assert_eq!(
            parse(json!({ "name": "  ", "token": format!(" {} ", token()), "allSessions": true, "model": " opus[1m] " }), true),
            Ok(json!({ "kind": "telegram", "name": "Telegram", "token": token(), "allSessions": true, "markRelayed": false, "model": "opus[1m]" }))
        );
        assert_eq!(parse(json!({ "name": "x".repeat(50) }), false).map(|read| read["name"].as_str().map(str::len)), Ok(Some(40)));
        assert_eq!(parse(json!({}), true), Err(MessengerError::Token));
        assert_eq!(parse(json!({ "token": "123:short" }), false), Err(MessengerError::Token));
        assert_eq!(parse(json!([]), false), Err(MessengerError::Token));
        assert_eq!(parse(json!({ "token": token(), "model": "no spaces" }), true), Err(MessengerError::Model));
    }

    #[test]
    fn asks_each_app_for_its_own_keys() {
        let discord = format!("{}.abcdef.{}", "M".repeat(26), "x".repeat(38));
        let (bot, app) = (format!("xoxb-{}", "1".repeat(40)), format!("xapp-1-A1-{}", "1".repeat(40)));
        let said = |raw| parse(raw, true).map(|read| (read["kind"].clone(), read["name"].clone()));
        assert_eq!(said(json!({ "kind": "discord", "token": discord })), Ok((json!("discord"), json!("Discord"))));
        assert_eq!(said(json!({ "kind": "slack", "token": bot, "appToken": app })), Ok((json!("slack"), json!("Slack"))));
        for raw in [json!({ "kind": "discord", "token": token() }), json!({ "kind": "slack", "token": app, "appToken": bot }), json!({ "token": discord })] {
            assert_eq!(parse(raw, true), Err(MessengerError::Token));
        }
        assert_eq!(parse(json!({ "kind": "slack", "token": bot }), true), Err(MessengerError::AppToken));
        assert_eq!(parse(json!({ "kind": "slack", "appToken": app }), false), Err(MessengerError::Token), "both or none");
        assert_eq!(parse(json!({ "kind": "whatsapp", "token": token() }), true), Err(MessengerError::Unknown));
    }

    #[test]
    fn lists_the_ways_of_following_a_session() {
        assert_eq!(FOLLOW_MODES.map(|mode| mode.as_str().to_owned()), ["follow", "unfollow", "mute"]);
    }

    #[test]
    fn takes_the_known_shape_of_a_bot_id_once() {
        assert_eq!(parse_messenger_ids(&json!(["abcd1234", "abcd1234", "zzzz9999"])), Some(vec!["abcd1234".to_owned(), "zzzz9999".to_owned()]));
        for refused in [json!(["short"]), json!([1]), json!("abcd1234"), json!(vec!["abcd1234"; 11])] {
            assert_eq!(parse_messenger_ids(&refused), None, "{refused}");
        }
    }
}
