//! The panel of the first mod: its page in a web view laid over the window. What the window answers to the mod kit is
//! in `atrium_core::modview`.

use atrium_core::modview::{Ask, answer, asked, base, bridge, leaving, sessions_data, stays, theme};
use atrium_core::state::Change;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use gpui_webview::WebView;
use serde_json::Value;

use crate::window::{Changed, Model};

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
        cx.subscribe_in(&model, window, |this, _, Changed(change): &Changed, window, cx| match change {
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
            self.tell(&sessions_data(self.model.read(cx).sessions()), cx);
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
