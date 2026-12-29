//! The chat bots (`shared/messengers.ts`, `shared/slack-app.ts`): the keys each app gives, and the page where the Slack
//! app is made.

use serde_json::json;

pub use shared::accounts::messengers::{MESSENGER_KINDS, is_slack_app_token, is_token, messenger_name};

use super::js::encode_uri_component;

/// Where Slack makes the app, all of it filled in.
pub fn slack_app_address(description: &str, command: &str, hint: &str) -> String {
    let manifest = json!({
        "display_information": { "name": "Snowkite", "description": description, "background_color": "#1a1a1e" },
        "features": {
            "app_home": { "home_tab_enabled": false, "messages_tab_enabled": true, "messages_tab_read_only_enabled": false },
            "bot_user": { "display_name": "Snowkite", "always_online": false },
            "slash_commands": [{ "command": "/snowkite", "description": command, "usage_hint": hint, "should_escape": false }],
        },
        "oauth_config": { "scopes": { "bot": ["chat:write", "commands", "files:read", "files:write", "im:history", "reactions:write"] } },
        "settings": {
            "event_subscriptions": { "bot_events": ["message.im"] },
            "interactivity": { "is_enabled": true },
            "org_deploy_enabled": false, "socket_mode_enabled": true, "token_rotation_enabled": false,
        },
    });
    format!("https://api.slack.com/apps?new_app=1&manifest_json={}", encode_uri_component(&manifest.to_string()))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::protocol::MessengerKind;

    #[test]
    fn each_app_has_keys_of_its_own() {
        let keys = [
            (MessengerKind::Telegram, format!("123456:{}", "a".repeat(35))),
            (MessengerKind::Discord, format!("{}.abcdef.{}", "M".repeat(26), "x".repeat(38))),
            (MessengerKind::Slack, format!("xoxb-{}", "1".repeat(40))),
        ];
        for (kind, _) in &keys {
            for (of, key) in &keys {
                assert_eq!(is_token(kind, key), kind == of, "{kind:?} {of:?}");
            }
        }
        assert!(is_slack_app_token(&format!("xapp-1-A1-{}", "1".repeat(40))) && !is_slack_app_token(&keys[2].1));
    }

    /// what `shared/slack-app.ts` gives for the same words, printed by node 22
    #[test]
    fn the_slack_app_is_the_one_of_the_page() {
        const PAGE: &str = "https://api.slack.com/apps?new_app=1&manifest_json=%7B%22display_information%22%3A%7B%22name%22%3A%22Snowkite%22%2C%22description%22%3A%22Suis%20l%E2%80%99app%20%26%20%C2%AB%20elle%20%C2%BB%22%2C%22background_color%22%3A%22%231a1a1e%22%7D%2C%22features%22%3A%7B%22app_home%22%3A%7B%22home_tab_enabled%22%3Afalse%2C%22messages_tab_enabled%22%3Atrue%2C%22messages_tab_read_only_enabled%22%3Afalse%7D%2C%22bot_user%22%3A%7B%22display_name%22%3A%22Snowkite%22%2C%22always_online%22%3Afalse%7D%2C%22slash_commands%22%3A%5B%7B%22command%22%3A%22%2Fsnowkite%22%2C%22description%22%3A%22Drive%22%2C%22usage_hint%22%3A%22run%2C%20help%22%2C%22should_escape%22%3Afalse%7D%5D%7D%2C%22oauth_config%22%3A%7B%22scopes%22%3A%7B%22bot%22%3A%5B%22chat%3Awrite%22%2C%22commands%22%2C%22files%3Aread%22%2C%22files%3Awrite%22%2C%22im%3Ahistory%22%2C%22reactions%3Awrite%22%5D%7D%7D%2C%22settings%22%3A%7B%22event_subscriptions%22%3A%7B%22bot_events%22%3A%5B%22message.im%22%5D%7D%2C%22interactivity%22%3A%7B%22is_enabled%22%3Atrue%7D%2C%22org_deploy_enabled%22%3Afalse%2C%22socket_mode_enabled%22%3Atrue%2C%22token_rotation_enabled%22%3Afalse%7D%7D";
        let read = |address: &str| {
            let (start, manifest) = address.split_once("manifest_json=").unwrap();
            let mut bytes = Vec::new();
            let mut rest = manifest.bytes();
            while let Some(byte) = rest.next() {
                let hex = |digit: u8| char::from(digit).to_digit(16).unwrap() as u8;
                bytes.push(if byte == b'%' { hex(rest.next().unwrap()) * 16 + hex(rest.next().unwrap()) } else { byte });
            }
            (start.to_owned(), serde_json::from_slice::<Value>(&bytes).unwrap())
        };
        let ours = slack_app_address("Suis l’app & « elle »", "Drive", "run, help");
        assert_eq!(read(&ours), read(PAGE));
        assert!(ours.contains("%C2%AB%20elle%20%C2%BB") && !ours.contains(' '));
    }
}
