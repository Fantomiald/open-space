//! Something of a conversation in large, over the window it was opened in (`src/command/Viewer.tsx`): a picture that
//! zooms, a page, a PDF, a video, or a text.

use std::sync::Arc;

use atrium_core::help::links::is_safe_url;
use atrium_core::net::link::Link;
use atrium_core::words::t;
use rune::{Cursor, Cx, Drag, El, ImageCache, ImageMenu, MagnifyEvent, NativeView, Phase, PresentedOutcome, ScrollSpec, Tx, WheelEvent, col, el, row, text};
use rune_kit::headless;
use serde_json::Value;

use super::load::{Decoding, Fetch};
use super::prose::Prose;
use super::shelf::{Holds, Shelf, What};
use super::web::Web;
use crate::desktop::files::{open_file, save_as};
use crate::desktop::webview::{Heard, why_not};
use crate::kit::{Button, Tone, icon_button};
use crate::screens::window::out;
use crate::theme::sizes;
use crate::{Atrium, MAIN, icons};

const MAX_SCALE: f32 = 8.0;
const CLICK_SCALE: f32 = 2.5;
/// how far the pointer may move for a press to still be a click rather than a drag
const CLICK_SLOP: f32 = 4.0;
/// the room kept on each side, where the cross is
const SIDE: f32 = 56.0;
/// what a page says when Escape was pressed in it (ESCAPE_RELAY, server/http.ts), as `modview::bridge` hands it on
const ESCAPE: &str = "\"open-space:escape\"";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Page,
    Pdf,
    Video,
    Markdown,
    Text,
}

/// Where what is shown comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// an address of `atrium_core::net::files`, or `/pages/<bundle>/`
    Server(String),
    /// a file not sent yet
    Here(Arc<[u8]>),
}

/// What the last button of the viewer opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Original {
    /// the file itself, in the system
    Itself,
    /// kept where the user says: an address as those of [`Source::Server`]
    Download { path: String, title: String },
    /// a web page
    Link { href: String, label: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Viewed {
    pub source: Source,
    /// what it is, for a screen reader, and its file name when it has an extension
    pub name: String,
    pub kind: Kind,
    /// under it; "" for none
    pub caption: String,
    pub original: Original,
    /// the key of what opened it, which has the keyboard again once it is closed
    pub back: String,
}

/// Where a picture is and how large, from its fitted place.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    scale: f32,
    x: f32,
    y: f32,
}

const FITTED: View = View { scale: 1.0, x: 0.0, y: 0.0 };

impl View {
    /// The view at `scale` that keeps the point of the picture under the pointer where it is. `at` is the pointer from
    /// the top left corner of the picture as it shows.
    fn zoomed(self, at: [f32; 2], scale: f32) -> Self {
        let next = if scale.is_finite() { scale.clamp(1.0, MAX_SCALE) } else { self.scale };
        if next == 1.0 {
            return FITTED;
        }
        let kept = |from: f32, at: f32| from + at - at / self.scale * next;
        Self { scale: next, x: kept(self.x, at[0]), y: kept(self.y, at[1]) }
    }
}

#[derive(Default)]
struct Page {
    // before the slot, which holds it
    web: Option<Web>,
    shelf: Option<Shelf>,
    slot: NativeView,
    size: (u32, u32),
    awaited: bool,
    trouble: Option<String>,
    /// the width and height of the video, once it said them
    video: Option<(f32, f32)>,
}

pub(super) struct Viewer {
    pub viewed: Viewed,
    /// the window it is over
    window: String,
    fetch: Fetch,
    image: Option<Decoding>,
    text: Option<String>,
    view: View,
    /// the view when the picture was grabbed, and whether it moved since
    grabbed: Option<(View, bool)>,
    page: Page,
}

fn window_of(key: Option<&str>) -> &str {
    key.unwrap_or(MAIN)
}

/// Shows it over the window of `tx`, in place of what was shown.
pub fn open(app: &mut Atrium, viewed: Viewed, tx: &mut Tx) {
    let fetch = match &viewed.source {
        // its files come as the web view asks for them
        Source::Server(_) if bundle(&viewed).is_some() => match &app.link {
            Some(_) => Fetch::Here(Arc::from(&[][..])),
            None => Fetch::Failed,
        },
        Source::Server(path) => Fetch::start(app, path),
        Source::Here(bytes) => Fetch::Here(bytes.clone()),
    };
    let window = window_of(tx.window_key()).to_owned();
    app.media.viewer = Some(Viewer { viewed, window, fetch, image: None, text: None, view: FITTED, grabbed: None, page: Page::default() });
}

fn close(app: &mut Atrium) {
    app.media.viewer = None;
}

/// The address of a page the server gives with its files.
fn bundle(viewed: &Viewed) -> Option<&str> {
    match &viewed.source {
        Source::Server(path) if viewed.kind == Kind::Page && path.starts_with("/pages/") => Some(path),
        _ => None,
    }
}

fn video_type(source: &Source, name: &str) -> &'static str {
    let path = match source {
        Source::Server(path) => path.split('?').next().unwrap_or_default(),
        Source::Here(_) => name,
    };
    match path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        _ => "video/mp4",
    }
}

impl Viewer {
    fn failed(&self) -> bool {
        self.fetch.failed() || self.image.as_ref().is_some_and(|picture| picture.image.error().is_some())
    }

    fn in_web_view(&self) -> bool {
        matches!(self.viewed.kind, Kind::Page | Kind::Pdf | Kind::Video)
    }

    /// What came is made ready to be drawn.
    fn read(&mut self, waker: Option<rune::Waker>) {
        let Fetch::Here(bytes) = &self.fetch else { return };
        match self.viewed.kind {
            Kind::Picture if self.image.is_none() => self.image = Some(Decoding::new(ImageCache::new(waker.unwrap_or_else(|| Arc::new(|| {}))).load(bytes.clone()))),
            // as a browser reads it: what is not UTF-8 is marked, not refused
            Kind::Markdown | Kind::Text if self.text.is_none() => self.text = Some(String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_owned()),
            _ => {}
        }
    }

    /// The address the web view opens, once there is one.
    fn address(&mut self, link: Option<&Link>) -> Option<String> {
        let Fetch::Here(bytes) = &self.fetch else { return None };
        if self.page.shelf.is_none() {
            let holds = match (bundle(&self.viewed), self.viewed.kind) {
                (Some(root), _) => Holds::Bundle(link?.clone(), root.to_owned()),
                (_, Kind::Pdf) => Holds::File(What::Pdf, bytes.clone()),
                (_, Kind::Video) => Holds::File(What::Video(video_type(&self.viewed.source, &self.viewed.name)), bytes.clone()),
                _ => Holds::File(What::Page, bytes.clone()),
            };
            match Shelf::open(holds) {
                Ok(shelf) => self.page.shelf = Some(shelf),
                Err(error) => self.page.trouble = Some(error.to_string()),
            }
        }
        self.page.shelf.as_ref().map(Shelf::url)
    }
}

pub(super) fn poll(app: &mut Atrium, tx: &mut Tx) -> bool {
    let window = window_of(tx.window_key()).to_owned();
    let Some(viewer) = &app.media.viewer else { return false };
    if viewer.window != window {
        // its window was closed: a video does not go on by itself
        let gone = window == MAIN && out::session_of(Some(&viewer.window)).is_some_and(|id| !app.state.desk.held().iter().any(|held| held == id));
        if gone {
            close(app);
        }
        return gone;
    }
    let (waker, link) = (app.waker.clone(), app.link.clone());
    let Some(viewer) = &mut app.media.viewer else { return false };
    let mut changed = viewer.fetch.poll(tx);
    viewer.read(waker.clone());
    changed |= viewer.image.as_mut().is_some_and(|picture| picture.poll(tx));
    if !viewer.in_web_view() {
        return changed;
    }
    if viewer.page.web.is_none() && viewer.page.trouble.is_none() && matches!(viewer.fetch, Fetch::Here(_)) {
        if let Some(why) = why_not() {
            viewer.page.trouble = Some(why);
            changed = true;
        } else if viewer.page.slot.in_window() {
            if let Some(url) = viewer.address(link.as_ref()) {
                match Web::open(&viewer.page.slot, &url, viewer.page.size, waker) {
                    Ok(web) => viewer.page.web = Some(web),
                    Err(error) => viewer.page.trouble = Some(error.to_string()),
                }
            }
            changed = true;
        } else {
            await_holder(viewer, tx);
        }
    }
    while let Some(heard) = app.media.viewer.as_ref().and_then(|viewer| viewer.page.web.as_ref()).and_then(Web::heard) {
        hear(app, heard, tx);
        changed = true;
    }
    changed
}

fn hear(app: &mut Atrium, heard: Heard, tx: &mut Tx) {
    let Some(viewer) = &mut app.media.viewer else { return };
    match heard {
        Heard::Said(message) if message == ESCAPE => close(app),
        Heard::Said(message) => {
            let said: Value = serde_json::from_str(&message).unwrap_or_default();
            let side = |at: usize| said["videoSize"][at].as_f64().map(|side| side as f32).filter(|side| (1.0..=32_768.0).contains(side));
            if viewer.viewed.kind == Kind::Video
                && let (Some(width), Some(height)) = (side(0), side(1))
            {
                viewer.page.video = Some((width, height));
            }
        }
        // a page that asks for a bad address is not worth a word
        Heard::Left(url) => drop(tx.open_url(&url)),
        Heard::Loaded => {}
        Heard::Stopped => {
            viewer.page.web = None;
            viewer.page.trouble = Some(String::new());
        }
    }
}

/// The web view needs its holder in the window, and Rune puts it there once the frame is drawn, waking nobody: asks to
/// be told when that frame is on screen.
fn await_holder(viewer: &mut Viewer, tx: &mut Tx) {
    if std::mem::replace(&mut viewer.page.awaited, true) {
        return;
    }
    tx.after_presented(|app: &mut Atrium, outcome, _| {
        let Some(viewer) = &mut app.media.viewer else { return };
        // a frame that was dropped (the window was hidden) is asked for again
        if outcome == PresentedOutcome::Discarded {
            viewer.page.awaited = false;
        }
        if let Some(wake) = &app.waker {
            wake();
        }
    });
}

pub(super) fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let viewer = app.media.viewer.as_ref().filter(|viewer| viewer.window == window_of(cx.window_key()))?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.viewer;
    let viewed = &viewer.viewed;
    let window = cx.window_size();
    // the bar, and the room above and under
    let (wide, high) = ((window.0 * 0.92).min(window.0 - 2.0 * SIDE).max(80.0), (window.1 - 144.0).max(80.0));
    let stage = match viewer.viewed.kind {
        Kind::Picture => picture(app, viewer, wide, high),
        Kind::Page | Kind::Pdf => web(app, viewer, wide.min(1280.0), high + 40.0),
        Kind::Video => {
            let (width, height) = viewer.page.video.unwrap_or((16.0, 9.0));
            let width = wide.min(1024.0).min(high * width / height);
            web(app, viewer, width, width * viewer.page.video.map_or(9.0 / 16.0, |(width, height)| height / width))
        }
        Kind::Markdown | Kind::Text => sheet(app, viewer, wide.min(832.0), high + 40.0),
    };
    let cross = icon_button("viewer-close", words.close, icons::close()).on_press(|app: &mut Atrium, _: &mut Tx| close(app)).build(theme).autofocus();
    let cross = row().radius(sizes::RADIUS_MD).fill(c.overlay_strong).child(cross);
    // the same room on both sides: what is shown is in the middle
    let line = row().items_start().gap(sizes::SPACE_2).child(el().w(sizes::HEIGHT).h(1.0)).child(stage).child(cross);
    let figure = col().key("viewer-figure").items_center().gap(sizes::SPACE_2).child(line).child(bar(app, viewed, wide.min(960.0)));
    let mut layer = vec![];
    let name = if viewed.caption.is_empty() { &viewed.name } else { &viewed.caption };
    headless::Dialog::new("viewer")
        .open(true)
        .label(name.clone())
        .content(figure.focus_return(viewed.back.clone()))
        .scrim(el().fill(c.overlay_strong))
        .on_close_handler(rune::TxHandler::new(|app: &mut Atrium, _: &mut Tx| close(app)))
        .build(&mut layer);
    Some(el().key("viewer-layer").absolute(0.0, 0.0).w_full().h_full().children(layer))
}

/// Under what is shown: its caption, and what can be done with the original.
fn bar(app: &Atrium, viewed: &Viewed, width: f32) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed;
    let line = row()
        .key("viewer-bar")
        .max_w(width)
        .items_center()
        .gap(sizes::SPACE_3)
        .pl(sizes::SPACE_3)
        .pr(sizes::SPACE_1)
        .py(sizes::SPACE_1)
        .radius(sizes::RADIUS_MD)
        .fill(c.overlay_strong);
    let caption = text(viewed.caption.clone()).font(sizes::BODY).color(c.text).wrap().wrap_anywhere();
    let kept = match (&viewed.source, viewed.kind) {
        (Source::Server(path), Kind::Picture | Kind::Video) => {
            let (path, title) = (path.clone(), saved_name(viewed, path));
            let keep = icon_button("viewer-download", words.files.download, icons::download());
            Some(keep.on_press(move |_: &mut Atrium, tx: &mut Tx| save_as(path.clone(), &title, tx)).build(theme))
        }
        _ => None,
    };
    let button = |name: &str| Button::new("viewer-original", name).tone(Tone::Quiet);
    let original = match &viewed.original {
        Original::Itself => button(words.viewer.original).on_press(|app: &mut Atrium, tx: &mut Tx| open_original(app, tx)),
        Original::Download { path, title } => {
            let (path, title) = (path.clone(), title.clone());
            button(words.files.download).on_press(move |_: &mut Atrium, tx: &mut Tx| save_as(path.clone(), &title, tx))
        }
        Original::Link { href, label } => {
            let href = href.clone();
            button(label).on_press(move |_: &mut Atrium, tx: &mut Tx| {
                if is_safe_url(&href) {
                    // refused by the system: the button stays
                    let _ = tx.open_url(&href);
                }
            })
        }
    };
    // a file not sent yet has no address: only a picture can be handed over
    let nowhere = viewed.original == Original::Itself && matches!(&viewed.source, Source::Here(bytes) if picture_end(bytes).is_none());
    line.children((!viewed.caption.is_empty()).then(|| caption.shrink().min_w(0.0))).children(kept).children((!nowhere).then(|| original.build(theme)))
}

/// The name of a file when it has an extension ("cover.png"), else the one it is stored under (a pasted picture is just
/// called "Image").
fn saved_name(viewed: &Viewed, path: &str) -> String {
    let extension = viewed.name.rsplit_once('.').is_some_and(|(_, end)| !end.is_empty() && end.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'));
    let stored = path.split('?').next().and_then(|path| path.rsplit('/').next()).unwrap_or_default();
    match (extension, stored) {
        (true, _) => viewed.name.clone(),
        // the page of a bundle, which has no name of its own
        (false, "") => "page.html".to_owned(),
        _ => stored.to_owned(),
    }
}

/// How a picture's file ends, by what it holds: its name comes from outside, and the system would run some.
fn picture_end(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// A copy of a picture, in a new folder nobody else on the computer can read or guess.
fn copy(bytes: &[u8], end: &str) -> std::io::Result<std::path::PathBuf> {
    let folder = std::env::temp_dir().join(format!("atrium-{}", super::shelf::token()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder)?;
    let file = folder.join(format!("picture.{end}"));
    std::fs::write(&file, bytes)?;
    Ok(file)
}

/// The file itself: a picture in the system's own viewer, a page or a PDF in a window of the app, the rest to be kept.
fn open_original(app: &mut Atrium, tx: &mut Tx) {
    let Some(viewer) = &app.media.viewer else { return };
    if let (Kind::Picture, Fetch::Here(bytes)) = (viewer.viewed.kind, &viewer.fetch)
        && let Some(end) = picture_end(bytes)
    {
        let opened = copy(bytes, end).map_err(|error| error.to_string()).and_then(|file| tx.open_path(file).map_err(|error| error.to_string()));
        if let Err(why) = opened {
            app.warn(&why, tx);
        }
        return;
    }
    let Source::Server(path) = &viewer.viewed.source else { return };
    let (path, name, kind) = (path.clone(), saved_name(&viewer.viewed, path), viewer.viewed.kind);
    if matches!(kind, Kind::Page | Kind::Pdf) && !path.starts_with("/pages/") {
        open_file(app, path, &name, tx);
    } else {
        save_as(path, &name, tx);
    }
}

/// What is shown, raised over the window.
fn floating(app: &Atrium) -> El {
    app.look.theme.overlay.iter().fold(el().radius(sizes::RADIUS_MD), |shown, shadow| shown.box_shadow(*shadow))
}

/// Words in the place of what cannot be shown yet, or at all.
fn note(app: &Atrium, words: &str, width: f32) -> El {
    let c = &app.look.theme.colors;
    row()
        .key("viewer-note")
        .role("status")
        .label(words.to_owned())
        .w(width.min(480.0))
        .min_h(96.0)
        .padding(sizes::SPACE_5)
        .items_center()
        .justify_center()
        .radius(sizes::RADIUS_MD)
        .fill(c.work)
        .child(text(words.to_owned()).font(sizes::BODY).color(c.text_muted).wrap().a11y_hidden())
}

fn state(app: &Atrium, viewer: &Viewer, width: f32) -> El {
    let words = &t().session.feed.viewer;
    note(app, if viewer.failed() { words.unreadable } else { words.loading }, width)
}

fn viewer(app: &mut Atrium) -> Option<&mut Viewer> {
    app.media.viewer.as_mut()
}

/// A picture that zooms where the pointer is: the wheel or a pinch zooms, a drag moves it once zoomed, a click goes from
/// fitted to zoomed and back.
fn picture(app: &Atrium, shown: &Viewer, wide: f32, high: f32) -> El {
    let ready = shown.image.as_ref().map(|picture| &picture.image).filter(|image| image.is_ready() && image.error().is_none());
    let Some((image, size)) = ready.and_then(|image| Some((image, image.size()?))) else { return state(app, shown, wide) };
    let (width, height) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let fit = (wide / width).min(high / height).min(1.0);
    let (width, height) = (width * fit, height * fit);
    let view = shown.view;
    let cursor = match (view.scale > 1.0, shown.grabbed) {
        (false, _) => Cursor::ZoomIn,
        (true, Some((_, true))) => Cursor::Grabbing,
        (true, _) => Cursor::Grab,
    };
    let mut menu = ImageMenu::new(image);
    if let (Fetch::Here(bytes), Source::Server(path)) = (&shown.fetch, &shown.viewed.source) {
        menu = menu.save_bytes(bytes.clone()).file_name(saved_name(&shown.viewed, path));
    }
    let picture = floating(app)
        .key("viewer-picture")
        .role("img")
        .label(shown.viewed.name.clone())
        .absolute(view.x, view.y)
        .size(width * view.scale, height * view.scale)
        .fill(app.look.theme.colors.canvas)
        .pixels(image.pixels())
        .image_menu(menu)
        .cursor(cursor)
        .on_wheel(|app: &mut Atrium, event: WheelEvent, _: &mut Tx| {
            if let Some(shown) = viewer(app) {
                shown.view = shown.view.zoomed([event.x, event.y], shown.view.scale * (event.dy * 0.002).exp());
            }
            true
        })
        .on_magnify(|app: &mut Atrium, event: MagnifyEvent, _: &mut Tx| {
            if let Some(shown) = viewer(app) {
                shown.view = shown.view.zoomed([event.x, event.y], shown.view.scale * (1.0 + event.delta));
            }
            true
        })
        .on_drag(|app: &mut Atrium, drag: &mut Drag, _: &mut Tx| {
            let Some(shown) = viewer(app) else { return };
            match drag.phase {
                Phase::Down => shown.grabbed = Some((shown.view, false)),
                Phase::Move => {
                    if let Some((from, moved)) = &mut shown.grabbed {
                        *moved |= drag.dx.hypot(drag.dy) > CLICK_SLOP;
                        if *moved && from.scale > 1.0 {
                            shown.view = View { x: from.x + drag.dx, y: from.y + drag.dy, ..shown.view };
                        }
                    }
                }
                Phase::Up => {
                    if shown.grabbed.take().is_some_and(|(_, moved)| !moved) && !drag.cancelled() {
                        shown.view = shown.view.zoomed([drag.x, drag.y], if shown.view.scale > 1.0 { 1.0 } else { CLICK_SCALE });
                    }
                }
            }
        });
    el().key("viewer-stage").size(width, height).child(picture)
}

/// A page, a PDF or a video, in the system's web view.
fn web(app: &Atrium, viewer: &Viewer, width: f32, height: f32) -> El {
    if let Some(why) = &viewer.page.trouble {
        let words = t().session.feed.viewer.unreadable;
        return note(app, &if why.is_empty() { words.to_owned() } else { format!("{words} {why}") }, width);
    }
    if !matches!(viewer.fetch, Fetch::Here(_)) {
        return state(app, viewer, width);
    }
    floating(app)
        .key("viewer-page")
        .role("document")
        .label(viewer.viewed.name.clone())
        .size(width, height)
        .fill(app.look.theme.colors.canvas)
        .native_view(&viewer.page.slot)
        .on_layout_tx(|app: &mut Atrium, [_, _, width, height], tx| {
            let pixels = |points: f32| (points * tx.scale()).round() as u32;
            if let Some(viewer) = &mut app.media.viewer {
                viewer.page.size = (pixels(width), pixels(height));
                if let Some(web) = &viewer.page.web {
                    web.resize(viewer.page.size);
                }
            }
        })
}

/// A text file, on a sheet that scrolls.
fn sheet(app: &Atrium, viewer: &Viewer, width: f32, height: f32) -> El {
    let Some(words) = &viewer.text else { return state(app, viewer, width) };
    let c = &app.look.theme.colors;
    let inside = if viewer.viewed.kind == Kind::Markdown {
        Prose::new("viewer-text", words).build(app)
    } else {
        text(words.clone()).font(sizes::CODE).color(c.text).selectable(true).wrap().wrap_anywhere().w_full()
    };
    let body = col().w_full().px(sizes::SPACE_6).py(sizes::SPACE_5).selection_group(true).child(inside);
    floating(app)
        .key("viewer-sheet")
        .role("document")
        .label(viewer.viewed.name.clone())
        .size(width, height)
        .radius(sizes::RADIUS_MD)
        .clip_rounded(sizes::RADIUS_MD)
        .fill(c.work)
        .scroll(ScrollSpec::default())
        .child(body)
}

#[cfg(test)]
#[path = "viewer_tests.rs"]
pub(super) mod tests;
