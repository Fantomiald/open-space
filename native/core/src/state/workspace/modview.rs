//! The script that stands in for the page around a mod: what the window answers to the mod kit
//! (public/mod-kit/kit.js). The kit talks to the window around its frame; in a native window the page is alone, so
//! `window.parent` is replaced before it runs and the answers are dispatched to it as messages. The web view itself is
//! the toolkit's.

use serde_json::{Value, json};

use crate::protocol::Session;

/// What the kit asks that is answered here. The rest (quota, costs, pipeline, env, store, refresh, a trigger or a
/// pipeline to start, escape) is ignored.
#[derive(Debug, PartialEq)]
pub enum Ask {
    Ready,
    /// the height its content needs
    Size(f32),
    /// the sessions, watched or no longer
    Watch(bool),
}

pub fn asked(message: &str) -> Option<Ask> {
    let message: Value = serde_json::from_str(message).ok()?;
    match message["openSpace"].as_str()? {
        "ready" => Some(Ask::Ready),
        "size" => message["height"].as_f64().filter(|height| *height > 0.).map(|height| Ask::Size(height as f32)),
        kind @ ("watch" | "unwatch") if message["name"] == "sessions" => Some(Ask::Watch(kind == "watch")),
        _ => None,
    }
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
          if(event.defaultPrevented||!link||link.target==='_blank'||!/^https?:/.test(link.href)||link.href.startsWith({own}))return;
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

/// A model's name as the page writes it (modelName in shared/usage.ts).
pub fn model_name(model: &str) -> String {
    let Some(short) = model.strip_prefix("claude-") else { return model.to_owned() };
    let digits = |part: &str, count: usize| part.len() == count && part.bytes().all(|byte| byte.is_ascii_digit());
    let named = |family: &str, version: &str| format!("{}{} {version}", family[..1].to_uppercase(), &family[1..]);
    match *short.split('-').collect::<Vec<_>>() {
        [family @ ("fable" | "mythos" | "opus" | "sonnet" | "haiku"), major, ref rest @ ..] if !major.is_empty() && digits(major, major.len()) => match *rest {
            [] => named(family, major),
            [date] if digits(date, 8) => named(family, major),
            [minor] if digits(minor, 1) => named(family, &format!("{major}.{minor}")),
            [minor, date] if digits(minor, 1) && digits(date, 8) => named(family, &format!("{major}.{minor}")),
            _ => short.to_owned(),
        },
        [major, minor, family @ ("sonnet" | "haiku" | "opus"), ..] if digits(major, 1) && digits(minor, 1) => named(family, &format!("{major}.{minor}")),
        _ => short.to_owned(),
    }
}

/// The sessions as a mod sees them (sessionsForMods in src/state/mods.ts): nothing of their conversations.
pub fn sessions_for_mods(sessions: &[Session]) -> Value {
    sessions
        .iter()
        .map(|session| {
            let given = |key: &str| session.rest.get(key).cloned().unwrap_or(Value::Null);
            let text = |key: &str| session.rest.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
            let folder = text("checkout").or_else(|| text("cwd")).unwrap_or_default();
            json!({
                "id": session.id,
                "name": session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name),
                "state": session.state,
                "resting": session.resting,
                "folder": folder.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(folder),
                "tags": session.rest.get("tags").filter(|tags| !tags.is_null()).cloned().unwrap_or_else(|| json!([])),
                "model": model_name(text("activeModel").or_else(|| text("model")).unwrap_or_default()),
                "turns": given("turns"),
                "createdAt": given("createdAt"),
                "stateSince": given("stateSince"),
                "busySince": given("busySince"),
                "subagents": session.rest.get("subagents").and_then(Value::as_array).map_or(0, Vec::len),
                "context": given("context"),
            })
        })
        .collect()
}

/// The message that hands the sessions to a mod that watches them.
pub fn sessions_data(sessions: &[Session]) -> Value {
    json!({ "openSpace": "data", "name": "sessions", "value": sessions_for_mods(sessions) })
}

#[cfg(test)]
mod tests {
    use super::{Ask, answer, asked, base, leaving, model_name, sessions_data, sessions_for_mods, stays, theme};
    use crate::protocol::Session;
    use serde_json::{Value, json};

    const URL: &str = "http://demo.localhost:5001/mods/k3y/demo/";

    #[test]
    fn what_the_kit_asks_is_read() {
        let said = |message: Value| asked(&message.to_string());
        assert_eq!(said(json!({ "openSpace": "ready", "kind": "ready" })), Some(Ask::Ready));
        assert_eq!(said(json!({ "openSpace": "size", "kind": "size", "height": 212 })), Some(Ask::Size(212.)));
        assert_eq!(said(json!({ "openSpace": "watch", "kind": "watch", "name": "sessions" })), Some(Ask::Watch(true)));
        assert_eq!(said(json!({ "openSpace": "unwatch", "kind": "unwatch", "name": "sessions" })), Some(Ask::Watch(false)));
    }

    #[test]
    fn the_rest_and_garbage_are_ignored() {
        for message in [
            r#"{"openSpace":"watch","name":"quota"}"#,
            r#"{"openSpace":"env"}"#,
            r#"{"openSpace":"run-trigger"}"#,
            r#"{"openSpace":"size","height":"tall"}"#,
            r#"{"openSpace":"size","height":-3}"#,
            r#"{"openSpace":1}"#,
            r#""ready""#,
            "[",
            "",
        ] {
            assert_eq!(asked(message), None, "{message}");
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

    fn session(value: Value) -> Session {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_sessions_have_the_shape_the_page_gives_them() {
        let full = session(json!({
            "id": "a", "name": "Session 1", "title": "Fix the total", "state": "work", "resting": true, "cwd": "/w/app", "checkout": "/w/shop/",
            "tags": ["ui"], "model": "claude-opus-4-1", "activeModel": "claude-sonnet-5-6", "turns": 3, "createdAt": 10, "stateSince": 20,
            "busySince": 15, "subagents": [{}, {}], "context": { "used": 5, "max": 9 }, "secretThing": "not for mods",
        }));
        let bare = session(
            json!({ "id": "b", "name": "Session 2", "title": "", "state": "wait", "cwd": "C:\\w\\api", "model": "claude-fable-5", "turns": 0, "createdAt": 1, "stateSince": 2 }),
        );
        assert_eq!(
            sessions_for_mods(&[full, bare]),
            json!([
                { "id": "a", "name": "Fix the total", "state": "work", "resting": true, "folder": "shop", "tags": ["ui"], "model": "Sonnet 5.6", "turns": 3,
                  "createdAt": 10, "stateSince": 20, "busySince": 15, "subagents": 2, "context": { "used": 5, "max": 9 } },
                { "id": "b", "name": "Session 2", "state": "wait", "resting": false, "folder": "api", "tags": [], "model": "Fable 5", "turns": 0,
                  "createdAt": 1, "stateSince": 2, "busySince": null, "subagents": 0, "context": null },
            ])
        );
    }

    #[test]
    fn the_sessions_are_told_as_the_data_the_kit_watches() {
        let one = session(json!({ "id": "a", "name": "Session 1", "state": "wait" }));
        let told = sessions_data(std::slice::from_ref(&one));
        assert_eq!((told["openSpace"].as_str(), told["name"].as_str()), (Some("data"), Some("sessions")));
        assert_eq!(told["value"], sessions_for_mods(std::slice::from_ref(&one)));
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
