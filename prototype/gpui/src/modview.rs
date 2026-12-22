//! The panel of the first mod: its page in a web view laid over the window, and what the window answers to the mod
//! kit (public/mod-kit/kit.js). The kit talks to the window around its frame; here the page is alone, so
//! `window.parent` is replaced before it runs and the answers are dispatched to it as messages.

use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use gpui_webview::WebView;
use serde_json::{Value, json};

use crate::state::{Change, Session};
use crate::window::Model;

/// What the kit asks that is answered here. The rest (quota, costs, pipeline, env, store, refresh, a trigger or a
/// pipeline to start, escape) is ignored.
#[derive(Debug, PartialEq)]
enum Ask {
    Ready,
    /// the height its content needs
    Size(f32),
    /// the sessions, watched or no longer
    Watch(bool),
}

fn asked(message: &str) -> Option<Ask> {
    let message: Value = serde_json::from_str(message).ok()?;
    match message["openSpace"].as_str()? {
        "ready" => Some(Ask::Ready),
        "size" => message["height"].as_f64().filter(|height| *height > 0.).map(|height| Ask::Size(height as f32)),
        kind @ ("watch" | "unwatch") if message["name"] == "sessions" => Some(Ask::Watch(kind == "watch")),
        _ => None,
    }
}

/// The folder a mod's page is served from: its own address.
fn base(url: &str) -> &str {
    url.rfind('/').map_or(url, |end| &url[..=end])
}

/// Whether the page, or a frame in it, may load `url`.
// ponytail: WebKit does not say here whether a frame or the page asks, so a frame from elsewhere (a video) stays empty;
// a full version needs a navigation delegate of its own
fn stays(url: &str, own: &str) -> bool {
    url.starts_with(own) || matches!(url, "about:blank" | "about:srcdoc")
}

/// Whether a window the page opens goes to the browser. Never the mod's own address: it holds its key.
fn leaving(url: &str, own: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && !url.starts_with(own)
}

/// Runs before the page. A link out of the mod is opened as a new window, which goes to the browser.
fn bridge(own: &str) -> String {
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
fn answer(message: &Value) -> String {
    format!("dispatchEvent(Object.assign(new Event('message'),{{data:{message},source:window.parent}}))")
}

/// A few fixed colours under the names of the page's design tokens (MOD_TOKENS in src/state/mods.ts), in the shape of
/// `currentTheme`.
fn theme(dark: bool) -> Value {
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
fn model_name(model: &str) -> String {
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
fn sessions_for_mods(sessions: &[Session]) -> Value {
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

/// What the web view tells, outside of GPUI.
enum Heard {
    /// the page, through `window.parent.postMessage`
    Said(String),
    /// an address for the browser
    Left(String),
}

struct Page {
    web: Entity<WebView>,
    /// what was loaded: the page is made again when either changes
    url: String,
    version: u64,
    /// the kit asked for the theme
    ready: bool,
    watching: bool,
    /// the height its content needs, once the kit said it
    fit: Option<f32>,
    _heard: Task<()>,
}

pub struct ModView {
    model: Model,
    shown: bool,
    page: Option<Page>,
    /// why there is no page, when there is a mod
    trouble: Option<String>,
    /// the sessions changed and will be told once the changes at hand are all in
    stale: bool,
}

impl ModView {
    pub fn new(model: Model, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe_in(&model, window, |this, _, change: &Change, window, cx| match change {
            Change::Mods => this.load(window, cx),
            Change::Sessions | Change::Session(_) => this.sessions_changed(cx),
            _ => {}
        })
        .detach();
        cx.observe_global::<Theme>(|this, cx| this.tell_theme(cx)).detach();
        Self { model, shown: true, page: None, trouble: None, stale: false }
    }

    /// Told when the panel is closed or opened: a web view stays over the window unless hidden.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shown = shown;
        if let Some(page) = &self.page {
            page.web.update(cx, |web, _| if shown { web.show() } else { web.hide() });
        }
        // what it was not told while closed
        self.tell_sessions(cx);
        cx.notify();
    }

    /// Shows the first mod, when it is not the one shown.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.model.read(cx).mods().first().map(|first| (first.url.clone(), first.version));
        if first.as_ref().map(|(url, version)| (url, version)) == self.page.as_ref().map(|page| (&page.url, &page.version)) {
            return;
        }
        // the one before is hidden as it is dropped
        self.page = None;
        self.trouble = None;
        if let Some((url, version)) = first {
            match self.open(url, version, window, cx) {
                Ok(page) => self.page = Some(page),
                Err(error) => self.trouble = Some(format!("The mod could not be shown: {error}")),
            }
        }
        cx.notify();
    }

    fn open(&self, url: String, version: u64, window: &mut Window, cx: &mut Context<Self>) -> wry::Result<Page> {
        let (heard, mut hear) = unbounded();
        let own = base(&url).to_owned();
        let (said, spoken, kept) = (heard.clone(), own.clone(), own.clone());
        let builder = wry::WebViewBuilder::new()
            .with_url(&url)
            .with_initialization_script(bridge(&own))
            .with_ipc_handler(move |request| {
                // every frame has the channel: only the mod's own page is listened to
                if request.uri().to_string().starts_with(&spoken) {
                    let _ = said.unbounded_send(Heard::Said(request.into_body()));
                }
            })
            .with_navigation_handler(move |to| stays(&to, &kept))
            .with_new_window_req_handler(move |to, _| {
                if leaving(&to, &own) {
                    let _ = heard.unbounded_send(Heard::Left(to));
                }
                wry::NewWindowResponse::Deny
            })
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            // the keyboard stays where it is until the page is clicked
            .with_focused(false)
            // nothing of it is left on the disk
            .with_incognito(true);
        let mut web = WebView::build(builder, window, cx)?;
        #[cfg(target_os = "macos")]
        {
            use wry::WebViewExtMacOS;
            // as in a browser, only a click opens a window: a script cannot fill the browser with tabs
            // SAFETY: called on the main thread, on a web view that is alive
            unsafe { web.raw().webview().configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false) };
        }
        if !self.shown {
            web.hide();
        }
        let _heard = cx.spawn_in(window, async move |this, cx| {
            while let Some(heard) = hear.next().await {
                if this.update(cx, |this, cx| this.hear(heard, cx)).is_err() {
                    return;
                }
            }
        });
        #[cfg(all(feature = "shot", target_os = "macos"))]
        proof::start(window, cx);
        Ok(Page { web: cx.new(|_| web), url, version, ready: false, watching: false, fit: None, _heard })
    }

    fn hear(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let message = match heard {
            Heard::Left(url) => return cx.open_url(&url),
            Heard::Said(message) => message,
        };
        let Some(page) = &mut self.page else { return };
        match asked(&message) {
            Some(Ask::Ready) => {
                page.ready = true;
                self.tell_theme(cx);
            }
            Some(Ask::Size(height)) => {
                page.fit = Some(height);
                cx.notify();
            }
            Some(Ask::Watch(watching)) => {
                page.watching = watching;
                self.tell_sessions(cx);
            }
            None => {}
        }
    }

    fn tell(&self, message: &Value, cx: &App) {
        if let Some(page) = &self.page {
            // a page that is going away hears nothing
            let _ = page.web.read(cx).raw().evaluate_script(&answer(message));
        }
    }

    fn tell_theme(&self, cx: &mut Context<Self>) {
        if self.page.as_ref().is_some_and(|page| page.ready) {
            self.tell(&theme(cx.theme().mode.is_dark()), cx);
        }
    }

    fn tell_sessions(&self, cx: &mut Context<Self>) {
        if self.shown && self.page.as_ref().is_some_and(|page| page.watching) {
            let value = sessions_for_mods(self.model.read(cx).sessions());
            self.tell(&json!({ "openSpace": "data", "name": "sessions", "value": value }), cx);
        }
    }

    // ponytail: the whole list at each batch of news, as the page does; send at most every so often if it shows
    fn sessions_changed(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.stale, true) {
            let this = cx.entity();
            cx.defer(move |cx| {
                this.update(cx, |this, cx| {
                    this.stale = false;
                    this.tell_sessions(cx);
                })
            });
        }
    }
}

impl Render for ModView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let body = self.shown.then(|| match &self.page {
            // as tall as its content, no taller than the panel
            Some(page) => div().w_full().h_full().when_some(page.fit, |body, fit| body.max_h(px(fit))).child(page.web.clone()).into_any_element(),
            None => {
                let line = self.trouble.clone().unwrap_or_else(|| "No mod".to_owned());
                div().id("no-mod").role(Role::Label).p_3().child(line).into_any_element()
            }
        });
        div().size_full().children(body)
    }
}

/// What `--shot` does not hold: with ATRIUM_MOD_PROOF=<folder>, the page's picture in the theme it was given (mod.png)
/// and in the other one (mod-other.png), taken by WebKit, what ATRIUM_MOD_SCRIPT returns in the page (its text by
/// default), and whether closing the panel hides it.
#[cfg(all(feature = "shot", target_os = "macos"))]
mod proof {
    use std::path::PathBuf;
    use std::time::Duration;

    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
    use gpui_kit::*;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError};
    use wry::WebViewExtMacOS;

    use super::ModView;

    pub fn start(window: &mut Window, cx: &mut Context<ModView>) {
        let Some(folder) = std::env::var_os("ATRIUM_MOD_PROOF").map(PathBuf::from) else { return };
        let script = std::env::var("ATRIUM_MOD_SCRIPT").unwrap_or_else(|_| "document.body.innerText".to_owned());
        cx.spawn_in(window, async move |this, cx| {
            let timer = cx.background_executor().clone();
            let wait = |milliseconds| timer.timer(Duration::from_millis(milliseconds));
            let web = |this: &ModView, cx: &App| this.page.as_ref().map(|page| page.web.read(cx).handle());
            wait(2000).await;
            let page = this.read_with(cx, web).ok().flatten()?;
            page.raw().evaluate_script_with_callback(&script, |value| println!("the page says: {value}")).ok()?;
            wait(500).await;
            snapshot(page.raw(), folder.join("mod.png"));
            wait(500).await;
            cx.update(|window, cx| {
                let other = if cx.theme().mode.is_dark() { ThemeMode::Light } else { ThemeMode::Dark };
                Theme::change(other, Some(window), cx);
            })
            .ok()?;
            wait(500).await;
            snapshot(page.raw(), folder.join("mod-other.png"));
            wait(500).await;
            for shown in [false, true] {
                this.update(cx, |this, cx| this.set_shown(shown, cx)).ok()?;
                wait(200).await;
                println!("panel {}: web view hidden: {}", if shown { "open" } else { "closed" }, page.raw().webview().isHidden());
            }
            Some(())
        })
        .detach();
    }

    fn snapshot(web: &wry::WebView, file: PathBuf) {
        let done = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            // SAFETY: WebKit hands a live image, or null with an error
            let written = unsafe { image.as_ref() }.and_then(png).is_some_and(|png| std::fs::write(&file, png).is_ok());
            println!("{}: {}", file.display(), if written { "written" } else { "not written" });
        });
        // SAFETY: called on the main thread, on a web view that is alive
        unsafe { web.webview().takeSnapshotWithConfiguration_completionHandler(None, &done) };
    }

    fn png(image: &NSImage) -> Option<Vec<u8>> {
        let bitmap = NSBitmapImageRep::imageRepWithData(&*image.TIFFRepresentation()?)?;
        // SAFETY: no property is given
        let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(png.to_vec())
    }
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::{Ask, answer, asked, base, leaving, model_name, sessions_for_mods, stays, theme};
    use crate::state::Session;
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
