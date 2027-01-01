//! The script that stands in for the page around a mod: what the window answers to the mod kit
//! (public/mod-kit/kit.js). The kit talks to the window around its frame; in a native window the page is alone, so
//! `window.parent` is replaced before it runs and the answers are dispatched to it as messages. The web view itself is
//! the toolkit's.
//!
//! [`heard`] reads every message of the kit; [`super::modpage`] answers them. [`asked`] is what the panel of one mod
//! answers so far.

use serde_json::{Value, json};

use shared::lists::tickets::parse_ticket;

use crate::protocol::{Preferences, Session, Ticket};
use crate::rules::mods::is_mod_call_name;
pub use crate::rules::usage::model_name;

/// What a mod may ask Snowkite for (`OpenSpace.watch` in the kit), and no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModData {
    Sessions,
    Quota,
    Costs,
    Pipeline,
    Connection,
}

impl ModData {
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Sessions, Self::Quota, Self::Costs, Self::Pipeline, Self::Connection].into_iter().find(|data| data.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Sessions => "sessions",
            Self::Quota => "quota",
            Self::Costs => "costs",
            Self::Pipeline => "pipeline",
            Self::Connection => "connection",
        }
    }
}

/// Every message of the kit.
#[derive(Debug, PartialEq)]
pub enum Said {
    Ready,
    /// the height its content needs
    Size(f32),
    Watch(ModData),
    Unwatch(ModData),
    Escape,
    /// the trigger its mod.json names, whatever the page says
    RunTrigger,
    /// on this task
    LaunchPipeline(String),
    /// the dialog that connects its mod to the service
    Connect,
    /// its service asked for `operation`, none for one that cannot be named so; `call` is its own number for the answer
    Call {
        call: String,
        operation: Option<String>,
        args: Value,
    },
    /// a new session with these words in its field, for this ticket, in this folder
    DraftSession {
        text: String,
        ticket: Option<Ticket>,
        folder: Option<String>,
    },
    OpenSession(String),
    Env,
    StoreGet(String),
    StoreSet(String, Value),
    /// the page refreshes itself (`on`), and says when it is done (`replies`)
    Refreshable {
        on: bool,
        replies: bool,
    },
    Refreshed,
}

/// A name a mod saves a value under (`isModStoreName`, shared/mods.ts).
fn store_name(value: &Value) -> Option<String> {
    let name = value.as_str()?;
    let letters = name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    (letters && (1..=64).contains(&name.len())).then(|| name.to_owned())
}

/// A message of the kit; none for anything else.
pub fn heard(message: &str) -> Option<Said> {
    let message: Value = serde_json::from_str(message).ok()?;
    let data = || ModData::parse(message["name"].as_str()?);
    Some(match message["openSpace"].as_str()? {
        "ready" => Said::Ready,
        "size" => Said::Size(message["height"].as_f64().filter(|height| *height > 0.)?.round() as f32),
        "watch" => Said::Watch(data()?),
        "unwatch" => Said::Unwatch(data()?),
        "escape" => Said::Escape,
        "run-trigger" => Said::RunTrigger,
        "launch-pipeline" => Said::LaunchPipeline(message["task"].as_str()?.to_owned()),
        "connect" => Said::Connect,
        "call" => {
            let name = |of: &str| message[of].as_str().filter(|name| is_mod_call_name(name)).map(str::to_owned);
            let args = Some(&message["args"]).filter(|args| args.is_object()).cloned();
            Said::Call { call: name("call")?, operation: name("operation"), args: args.unwrap_or_else(|| json!({})) }
        }
        "draft-session" => {
            let folder = message["folder"].as_str().filter(|folder| !folder.is_empty()).map(str::to_owned);
            Said::DraftSession { text: message["text"].as_str()?.to_owned(), ticket: parse_ticket(&message["ticket"]), folder }
        }
        "open-session" => Said::OpenSession(message["id"].as_str()?.to_owned()),
        "env" => Said::Env,
        "store-get" => Said::StoreGet(store_name(&message["name"])?),
        "store-set" => Said::StoreSet(store_name(&message["name"])?, message.get("value")?.clone()),
        "refreshable" => {
            let on = message["on"] == true;
            Said::Refreshable { on, replies: on && message["replies"] == true }
        }
        "refreshed" => Said::Refreshed,
        _ => return None,
    })
}

/// The folder a mod's page is served from: its own address.
pub fn base(url: &str) -> &str {
    url.rfind('/').map_or(url, |end| &url[..=end])
}

/// Whether the page, or a frame in it, may load `url`.
// ponytail: WebKit does not say here whether a frame or the page asks, so a frame from elsewhere (a video) stays empty;
// a full version needs a navigation delegate of its own
pub fn stays(url: &str, own: &str) -> bool {
    url.starts_with(own) || matches!(url, "about:blank" | "about:srcdoc")
}

/// Whether a window the page opens goes to the browser. Never the mod's own address: it holds its key.
pub fn leaving(url: &str, own: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && !url.starts_with(own)
}

/// Runs before the page. A link out of the mod is opened as a new window, which goes to the browser.
pub fn bridge(own: &str) -> String {
    let own = json!(own);
    format!(
        "Object.defineProperty(window,'parent',{{value:{{postMessage:(message)=>window.ipc.postMessage(JSON.stringify(message))}}}});
        addEventListener('click',(event)=>{{
          const link=event.target.closest?.('a[href]');
          if(event.defaultPrevented||!link||!/^https?:/.test(link.href)||link.href.startsWith({own}))return;
          event.preventDefault();
          window.open(link.href);
        }});"
    )
}

/// The script that hands `message` to the page as its parent would: the kit checks the source.
pub fn answer(message: &Value) -> String {
    format!("dispatchEvent(Object.assign(new Event('message'),{{data:{message},source:window.parent}}))")
}

/// A few fixed colours under the names of the page's design tokens (MOD_TOKENS in src/state/mods.ts), in the shape of
/// `currentTheme`.
pub fn theme(dark: bool) -> Value {
    const NAMES: [&str; 17] = [
        "color-scheme",
        "--color-text",
        "--color-text-muted",
        "--color-accent",
        "--color-accent-text",
        "--color-accent-soft",
        "--color-focus",
        "--color-border",
        "--color-border-strong",
        "--glass-edge",
        "--menu-solid",
        "--track",
        "--tone-reply",
        "--tone-permission",
        "--tone-error",
        "--tone-work",
        "--tone-idle",
    ];
    const DARK: [&str; 17] = [
        "dark",
        "#eceef2",
        "#8d93a0",
        "#e8e9ee",
        "#040406",
        "rgb(232 233 238 / 0.16)",
        "#e8e9ee",
        "#1f222a",
        "#34363e",
        "#1f222a",
        "#1c1e23",
        "rgb(236 238 242 / 0.22)",
        "#6fdc9b",
        "#ffb866",
        "#ff8f8a",
        "#8cc2ff",
        "#a0a5b3",
    ];
    const LIGHT: [&str; 17] = [
        "light",
        "#1c1e23",
        "#5f6673",
        "#1c1e23",
        "#ffffff",
        "rgb(28 30 35 / 0.12)",
        "#1c1e23",
        "#e3e5ea",
        "#c9ccd4",
        "#e3e5ea",
        "#ffffff",
        "rgb(28 30 35 / 0.18)",
        "#1a7f4b",
        "#9a5b00",
        "#c0342f",
        "#1d63c4",
        "#5f6673",
    ];
    let values = if dark { DARK } else { LIGHT };
    let vars: serde_json::Map<_, _> = NAMES.iter().zip(values).map(|(name, value)| ((*name).to_owned(), value.into())).collect();
    json!({ "openSpace": "theme", "vars": vars, "style": "classic", "language": "en", "reducedMotion": false })
}

/// The theme with the user's window style, language and wish for less motion (`currentTheme`, useModPage.tsx).
/// `system_reduced`: what the system says of motion.
pub fn theme_for(dark: bool, preferences: Option<&Preferences>, system_reduced: bool) -> Value {
    let mut theme = theme(dark);
    let chosen = |value: Option<&str>, otherwise: &str| Value::from(value.unwrap_or(otherwise));
    theme["style"] = chosen(preferences.and_then(|preferences| preferences.window_style.as_ref()).map(|style| style.as_str()), "classic");
    theme["language"] = chosen(preferences.and_then(|preferences| preferences.language.as_ref()).map(|language| language.as_str()), "fr");
    theme["reducedMotion"] = (system_reduced || preferences.is_some_and(|preferences| preferences.reduce_motion == Some(true))).into();
    theme
}

/// The sessions as a mod sees them (sessionsForMods in src/state/mods.ts): nothing of their conversations.
pub fn sessions_for_mods(sessions: &[Session]) -> Value {
    sessions
        .iter()
        .map(|session| {
            let text = |text: &Option<String>| text.as_deref().filter(|text| !text.is_empty()).map(str::to_owned);
            let folder = text(&session.checkout).unwrap_or_else(|| session.cwd.clone());
            let mut links: Vec<&str> = session.ticket.iter().map(|ticket| ticket.url.as_str()).collect();
            for link in session.pull_requests.iter().flatten() {
                if !links.contains(&link.url.as_str()) {
                    links.push(&link.url);
                }
            }
            let model = if session.active_model.is_empty() { &session.model } else { &session.active_model };
            json!({
                "id": session.id,
                "name": session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name),
                "state": session.state,
                "resting": session.resting,
                "folder": folder.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(&folder),
                "tags": session.tags.clone().unwrap_or_default(),
                "model": model_name(model),
                "turns": session.turns,
                // whole milliseconds, as the page gives them
                "createdAt": session.created_at as u64,
                "stateSince": session.state_since as u64,
                "busySince": session.busy_since.map(|at| at as u64),
                "subagents": session.subagents.len(),
                "context": session.context,
                "links": links,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{ModData, Said, answer, base, heard, leaving, model_name, sessions_for_mods, stays, theme, theme_for};
    use crate::protocol::Session;
    use serde_json::{Value, json};

    const URL: &str = "http://demo.localhost:5001/mods/k3y/demo/";

    #[test]
    fn what_the_kit_asks_is_read() {
        let said = |message: Value| heard(&message.to_string());
        assert_eq!(said(json!({ "openSpace": "ready", "kind": "ready" })), Some(Said::Ready));
        assert_eq!(said(json!({ "openSpace": "size", "kind": "size", "height": 212 })), Some(Said::Size(212.)));
        assert_eq!(said(json!({ "openSpace": "watch", "kind": "watch", "name": "sessions" })), Some(Said::Watch(ModData::Sessions)));
        assert_eq!(said(json!({ "openSpace": "unwatch", "kind": "unwatch", "name": "sessions" })), Some(Said::Unwatch(ModData::Sessions)));
    }

    #[test]
    fn garbage_is_ignored() {
        for message in [r#"{"openSpace":"size","height":"tall"}"#, r#"{"openSpace":"size","height":-3}"#, r#"{"openSpace":1}"#, r#""ready""#, "[", ""] {
            assert_eq!(heard(message), None, "{message}");
        }
    }

    #[test]
    fn the_page_stays_under_its_own_address() {
        let own = base(URL);
        for url in [URL, "http://demo.localhost:5001/mods/k3y/demo/other.html?a=1#b", "about:blank", "about:srcdoc"] {
            assert!(stays(url, own), "{url}");
        }
        for url in [
            "http://demo.localhost:5001/mods/k3y/other/",
            "http://demo.localhost:5001/",
            "http://demo.localhost:5002/mods/k3y/demo/",
            "http://other.localhost:5001/mods/k3y/demo/",
            "https://example.com/",
            "file:///etc/hosts",
            "data:text/html,a",
            "javascript:alert(1)",
        ] {
            assert!(!stays(url, own), "{url}");
        }
        assert_eq!(base("http://a.localhost:1/mods/k/a/index.html"), "http://a.localhost:1/mods/k/a/");
    }

    #[test]
    fn only_web_links_go_to_the_browser_never_the_mod_and_its_key() {
        let own = base(URL);
        assert!(leaving("https://example.com/a", own));
        assert!(leaving("http://127.0.0.1:5000/", own));
        for url in [URL, "file:///etc/hosts", "javascript:alert(1)", "mailto:a@example.com", "about:blank"] {
            assert!(!leaving(url, own), "{url}");
        }
    }

    #[test]
    fn a_link_to_a_new_tab_is_opened_by_the_bridge_like_any_other() {
        let bridge = super::bridge(base(URL));
        assert!(bridge.contains("window.open(link.href)"));
        assert!(!bridge.contains("_blank"), "WebKit asks `stays` about such a link first, and it is refused there");
    }

    const KIT: &str = include_str!("../../../../../public/mod-kit/kit.js");

    /// The words between quotes after each `before` in the kit.
    fn words_of_the_kit(before: &str) -> Vec<&'static str> {
        KIT.split(before).skip(1).filter_map(|rest| rest.split('\'').next()).collect()
    }

    #[test]
    fn every_kind_of_message_the_kit_says_is_known() {
        let mut kinds = words_of_the_kit("say({ kind: '");
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(
            kinds,
            [
                "call",
                "connect",
                "draft-session",
                "env",
                "escape",
                "launch-pipeline",
                "open-session",
                "ready",
                "refreshable",
                "refreshed",
                "run-trigger",
                "size",
                "store-get",
                "store-set",
                "unwatch",
                "watch"
            ]
        );
        for kind in kinds {
            let message = json!({ "openSpace": kind, "kind": kind, "name": "sessions", "height": 1, "task": "t", "value": 1, "on": true, "text": "t", "call": "1", "operation": "o", "id": "a" });
            assert!(heard(&message.to_string()).is_some(), "{kind}");
        }
    }

    #[test]
    fn every_event_the_kit_listens_to_has_its_message_here() {
        let mut events = words_of_the_kit("message.openSpace === '");
        events.sort_unstable();
        events.dedup();
        assert_eq!(events, ["answer", "data", "env", "refresh", "store", "theme"]);
    }

    #[test]
    fn what_each_kit_function_says_is_read_with_what_it_carries() {
        let said = |message: Value| heard(&message.to_string());
        let of = |kind: &str| json!({ "openSpace": kind });
        assert_eq!(said(json!({ "openSpace": "watch", "name": "quota" })), Some(Said::Watch(ModData::Quota)));
        assert_eq!(said(json!({ "openSpace": "unwatch", "name": "costs" })), Some(Said::Unwatch(ModData::Costs)));
        assert_eq!(said(of("env")), Some(Said::Env));
        assert_eq!(said(of("escape")), Some(Said::Escape));
        assert_eq!(said(of("run-trigger")), Some(Said::RunTrigger));
        assert_eq!(said(of("refreshed")), Some(Said::Refreshed));
        assert_eq!(said(json!({ "openSpace": "launch-pipeline", "task": "go" })), Some(Said::LaunchPipeline("go".into())));
        assert_eq!(said(json!({ "openSpace": "store-get", "name": "a" })), Some(Said::StoreGet("a".into())));
        assert_eq!(said(json!({ "openSpace": "store-set", "name": "a", "value": null })), Some(Said::StoreSet("a".into(), Value::Null)));
        assert_eq!(said(json!({ "openSpace": "refreshable", "on": true, "replies": true })), Some(Said::Refreshable { on: true, replies: true }));
        assert_eq!(said(json!({ "openSpace": "refreshable", "on": false })), Some(Said::Refreshable { on: false, replies: false }));
        for unknown in ["send", "preferences", "writeFile", "data", "theme", "eval"] {
            assert_eq!(said(of(unknown)), None, "{unknown}");
        }
    }

    #[test]
    fn the_theme_wears_the_users_style_language_and_motion() {
        let preferences = serde_json::from_value(json!({ "windowStyle": "light", "language": "fr", "reduceMotion": true })).unwrap();
        let worn = theme_for(false, Some(&preferences), false);
        assert_eq!((worn["style"].as_str(), worn["language"].as_str(), worn["reducedMotion"].as_bool()), (Some("light"), Some("fr"), Some(true)));
        let bare = theme_for(true, None, true);
        assert_eq!((bare["style"].as_str(), bare["language"].as_str(), bare["reducedMotion"].as_bool()), (Some("classic"), Some("fr"), Some(true)));
        assert_eq!(bare["vars"], theme(true)["vars"]);
    }

    fn session(value: Value) -> Session {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_sessions_have_the_shape_the_page_gives_them() {
        let full = session(json!({
            "id": "a", "name": "Session 1", "title": "Fix the total", "state": "work", "resting": true, "cwd": "/w/app", "checkout": "/w/shop/",
            "tags": ["ui"], "model": "claude-opus-4-1", "activeModel": "claude-sonnet-5-6", "turns": 3, "createdAt": 10, "stateSince": 20,
            "busySince": 15, "subagents": [{}, {}], "context": { "used": 5, "max": 9 }, "secretThing": "not for mods",
            "ticket": { "key": "#3", "title": "Total", "url": "https://github.com/acme/shop/issues/3" },
            "pullRequests": [{ "forge": "github", "host": "github.com", "repo": "acme/shop", "number": 4, "url": "https://github.com/acme/shop/pull/4", "title": "", "state": "open", "checks": "none", "review": "none", "watched": true }],
        }));
        let bare = session(
            json!({ "id": "b", "name": "Session 2", "title": "", "state": "wait", "cwd": "C:\\w\\api", "model": "claude-fable-5", "turns": 0, "createdAt": 1, "stateSince": 2 }),
        );
        assert_eq!(
            sessions_for_mods(&[full, bare]),
            json!([
                { "id": "a", "name": "Fix the total", "state": "work", "resting": true, "folder": "shop", "tags": ["ui"], "model": "Sonnet 5.6", "turns": 3,
                  "createdAt": 10, "stateSince": 20, "busySince": 15, "subagents": 2, "context": { "used": 5, "max": 9 }, "links": ["https://github.com/acme/shop/issues/3", "https://github.com/acme/shop/pull/4"] },
                { "id": "b", "name": "Session 2", "state": "wait", "resting": false, "folder": "api", "tags": [], "model": "Fable 5", "turns": 0,
                  "createdAt": 1, "stateSince": 2, "busySince": null, "subagents": 0, "context": null, "links": [] },
            ])
        );
    }

    #[test]
    fn a_model_is_named_as_the_page_names_it() {
        for (model, name) in [
            ("claude-opus-4-1-20250805", "Opus 4.1"),
            ("claude-sonnet-5-6", "Sonnet 5.6"),
            ("claude-fable-5", "Fable 5"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("claude-3-5-sonnet-20241022", "Sonnet 3.5"),
            ("claude-next", "next"),
            ("gpt-5", "gpt-5"),
            ("", ""),
        ] {
            assert_eq!(model_name(model), name, "{model}");
        }
    }

    #[test]
    fn light_and_dark_set_the_same_variables() {
        let (dark, light) = (theme(true), theme(false));
        assert_eq!(dark["openSpace"], "theme");
        assert_eq!(dark["vars"]["color-scheme"], "dark");
        assert_eq!(light["vars"]["color-scheme"], "light");
        // a variable set by one and not the other would stay after a switch
        let names = |theme: &Value| theme["vars"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(names(&dark), names(&light));
        assert_ne!(dark["vars"]["--color-text"], light["vars"]["--color-text"]);
    }

    #[test]
    fn an_answer_is_a_message_from_the_parent() {
        let script = answer(&json!({ "openSpace": "data", "value": "</script>\"'\u{2028}" }));
        assert_eq!(script, "dispatchEvent(Object.assign(new Event('message'),{data:{\"openSpace\":\"data\",\"value\":\"</script>\\\"'\u{2028}\"},source:window.parent}))");
    }
}
