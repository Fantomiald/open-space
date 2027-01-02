//! Something of a conversation in large, over the window it was opened in (`src/command/Viewer.tsx`): a picture that
//! zooms, a page, a PDF, a video, or a text.

use std::sync::Arc;

use rune::{
    Cursor, Cx, Drag, El, Image, ImageCache, ImageMenu, Key, KeyEvent, MagnifyEvent, NativeView, Phase, PresentedOutcome, ScrollSpec, Shadow, SurfaceFit, Tx, WheelEvent, col, el,
    row, text,
};
use rune_kit::headless;
use serde_json::Value;
use snowkite_core::help::links::is_safe_url;
use snowkite_core::net::link::Link;
use snowkite_core::state::workspace::files::{Preview, preview_of};
use snowkite_core::words::t;

use super::load::{Decoding, Fetch, Shown};
use super::prose::Prose;
use super::reading::{code, extension, table};
use super::shelf::{Holds, Shelf, What};
use super::web::Web;
use crate::desktop::files::{open_file, save_as};
use crate::desktop::preview::{Copy, Document};
use crate::desktop::webview::{Heard, why_not};
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::window::out;
use crate::theme::sizes;
use crate::{MAIN, Snowkite, icons};

const MAX_SCALE: f32 = 8.0;
const CLICK_SCALE: f32 = 2.5;
/// how far the pointer may move for a press to still be a click rather than a drag
const CLICK_SLOP: f32 = 4.0;
/// the room kept on each side, where the cross is
const SIDE: f32 = 56.0;
/// how far the proportions of two pictures may be from each other for them to be laid over
const SAME_RATIO: f32 = 0.02;
/// what a page says when Escape was pressed in it (`ESCAPE_RELAY`, server/src/web/http/served.rs), as `modview::bridge` hands it on
const ESCAPE: &str = "\"open-space:escape\"";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Page,
    Pdf,
    Video,
    Markdown,
    Text,
    /// a text with the colours of its language
    Code,
    /// a CSV
    Table,
    /// what the system alone can draw: a Word, an Excel, a HEIC
    Document,
}

/// Where what is shown comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// an address of `snowkite_core::net::files`, or `/pages/<bundle>/`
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
    document: Option<Document>,
    shelf: Option<Shelf>,
    slot: NativeView,
    size: (u32, u32),
    awaited: bool,
    trouble: Option<String>,
    /// the web view has no way to play it
    unplayable: bool,
    /// the width and height of the video, once it said them
    video: Option<(f32, f32)>,
}

pub(super) struct Viewer {
    pub viewed: Viewed,
    /// what it is shown with, itself included: the arrows go through them
    gallery: Vec<Viewed>,
    at: usize,
    /// how far from the left the first of two pictures shows, out of 100, once the second is laid over it
    overlaid: Option<f32>,
    /// the key of what opened the first one shown
    back: String,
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
pub fn open(app: &mut Snowkite, viewed: Viewed, tx: &mut Tx) {
    open_among(app, vec![viewed], 0, tx);
}

/// The same, for the `at`th of a `gallery`: the arrows go through it, and two pictures of the same shape can be laid one
/// over the other.
pub fn open_among(app: &mut Snowkite, gallery: Vec<Viewed>, at: usize, tx: &mut Tx) {
    let Some(back) = gallery.get(at).map(|viewed| viewed.back.clone()) else { return };
    let window = window_of(tx.window_key()).to_owned();
    show(app, gallery, at, window, back);
}

fn show(app: &mut Snowkite, gallery: Vec<Viewed>, at: usize, window: String, back: String) {
    let viewed = gallery[at].clone();
    // one of a gallery was drawn small before: it is shown at once
    let drawn = match (&viewed.source, viewed.kind) {
        (Source::Server(path), Kind::Picture) if gallery.len() > 1 => match app.media.pictures.borrow_mut().get(app, path) {
            Shown::Here(image, bytes) => Some((image, bytes)),
            _ => None,
        },
        _ => None,
    };
    let (image, fetch) = match (drawn, &viewed.source) {
        (Some((image, bytes)), _) => (Some(Decoding::new(image)), Fetch::Here(bytes)),
        // its files come as the web view asks for them
        (None, Source::Server(_)) if bundle(&viewed).is_some() => match &app.link {
            Some(_) => (None, Fetch::Here(Arc::from(&[][..]))),
            None => (None, Fetch::Failed),
        },
        (None, Source::Server(path)) => (None, Fetch::start(app, path)),
        (None, Source::Here(bytes)) => (None, Fetch::Here(bytes.clone())),
    };
    app.media.viewer = Some(Viewer { viewed, gallery, at, overlaid: None, back, window, fetch, image, text: None, view: FITTED, grabbed: None, page: Page::default() });
}

/// Shows the one before or after, when there is one.
fn step(app: &mut Snowkite, on: bool) {
    let Some(viewer) = &app.media.viewer else { return };
    let to = if on { viewer.at + 1 } else { viewer.at.wrapping_sub(1) };
    if viewer.overlaid.is_some() || to >= viewer.gallery.len() {
        return;
    }
    if let Some(Viewer { gallery, window, back, .. }) = app.media.viewer.take() {
        show(app, gallery, to, window, back);
    }
}

/// The arrows of the keyboard go through a gallery, but those of a video or of two pictures laid over are its own.
pub(super) fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let on = match event.key {
        Key::Left => false,
        Key::Right => true,
        _ => return false,
    };
    let theirs = |viewer: &Viewer| viewer.window == window_of(tx.window_key()) && viewer.gallery.len() > 1 && viewer.overlaid.is_none() && viewer.viewed.kind != Kind::Video;
    if !app.media.viewer.as_ref().is_some_and(theirs) {
        return false;
    }
    step(app, on);
    true
}

fn close(app: &mut Snowkite) {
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
        matches!(self.viewed.kind, Kind::Page | Kind::Pdf | Kind::Video | Kind::Document)
    }

    /// What came is made ready to be drawn.
    fn read(&mut self, waker: Option<rune::Waker>) {
        let Fetch::Here(bytes) = &self.fetch else { return };
        match self.viewed.kind {
            Kind::Picture if self.image.is_none() => self.image = Some(Decoding::new(ImageCache::new(waker.unwrap_or_else(|| Arc::new(|| {}))).load(bytes.clone()))),
            // as a browser reads it: what is not UTF-8 is marked, not refused
            Kind::Markdown | Kind::Text | Kind::Code | Kind::Table if self.text.is_none() => {
                let text = String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_owned();
                let drawn = match self.viewed.kind {
                    Kind::Code => code(&self.viewed.name, &text),
                    Kind::Table => table(&text),
                    _ => None,
                };
                // too long to be drawn: as it is written
                if let (None, Kind::Code | Kind::Table) = (&drawn, self.viewed.kind) {
                    self.viewed.kind = Kind::Text;
                }
                self.text = Some(drawn.unwrap_or(text));
            }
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

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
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
    if viewer.page.web.is_none() && viewer.page.document.is_none() && viewer.page.trouble.is_none() && matches!(viewer.fetch, Fetch::Here(_)) {
        if let Some(why) = why_not() {
            viewer.page.trouble = Some(why);
            changed = true;
        } else if viewer.page.slot.in_window() && viewer.viewed.kind == Kind::Document {
            let copy = Copy::new(&viewer.fetch.bytes(), &format!("file.{}", extension(&viewer.viewed.name))).ok();
            viewer.page.document = copy.and_then(|copy| Document::open(&viewer.page.slot, copy));
            viewer.page.trouble = viewer.page.document.is_none().then(String::new);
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

fn hear(app: &mut Snowkite, heard: Heard, tx: &mut Tx) {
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
            if viewer.viewed.kind == Kind::Video && said["videoFailed"] == true {
                viewer.page.web = None;
                viewer.page.unplayable = true;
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
    tx.after_presented(|app: &mut Snowkite, outcome, _| {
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

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let viewer = app.media.viewer.as_ref().filter(|viewer| viewer.window == window_of(cx.window_key()))?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.viewer;
    let viewed = &viewer.viewed;
    let window = cx.window_size();
    // the bar, and the room above and under
    let (wide, high) = ((window.0 * 0.92).min(window.0 - 2.0 * SIDE).max(80.0), (window.1 - 144.0).max(80.0));
    let pair = pair(app, viewer);
    let laid = pair.as_ref().zip(viewer.overlaid);
    let stage = match viewer.viewed.kind {
        _ if let Some((pair, at)) = laid => overlay_of(app, viewer, pair, at, wide, high),
        Kind::Picture => picture(app, viewer, wide, high),
        Kind::Page | Kind::Pdf | Kind::Document => web(app, viewer, wide.min(1280.0), high + 40.0),
        Kind::Video => {
            let (width, height) = viewer.page.video.unwrap_or((16.0, 9.0));
            let width = wide.min(1024.0).min(high * width / height);
            web(app, viewer, width, width * viewer.page.video.map_or(9.0 / 16.0, |(width, height)| height / width))
        }
        Kind::Code | Kind::Table => sheet(app, viewer, wide.min(1024.0), high + 40.0),
        Kind::Markdown | Kind::Text => sheet(app, viewer, wide.min(832.0), high + 40.0),
    };
    let shown_with = if laid.is_some() { 1 } else { viewer.gallery.len() };
    let arrow = |on: bool| {
        let (name, icon, key) = if on { (words.next, icons::chevron_right(), "viewer-next") } else { (words.previous, icons::chevron_left(), "viewer-previous") };
        let last = if on { viewer.at + 2 == shown_with } else { viewer.at == 1 };
        let button = icon_button(key, name, icon).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            step(app, on);
            // this arrow goes away with the last one: the keyboard does not
            if last {
                tx.focus(if on { "viewer-previous" } else { "viewer-next" }, false);
            }
        });
        row().radius(sizes::RADIUS_MD).fill(c.overlay_strong).child(button.build(theme))
    };
    let before = (shown_with > 1 && viewer.at > 0).then(|| arrow(false));
    let after = (viewer.at + 1 < shown_with).then(|| arrow(true));
    let cross = icon_button("viewer-close", words.close, icons::close()).on_press(|app: &mut Snowkite, _: &mut Tx| close(app)).build(theme).autofocus();
    let cross = row().radius(sizes::RADIUS_MD).fill(c.overlay_strong).child(cross);
    // the same room on both sides: what is shown is in the middle
    let side = || col().w(sizes::HEIGHT).justify_center();
    // the arrow is at half the height, whatever is over it
    let right = side().child(cross).child(col().grow(1.0).justify_center().children(after)).child(el().h(sizes::HEIGHT));
    let line = row().gap(sizes::SPACE_2).child(side().children(before)).child(stage).child(right);
    let bar = bar(app, viewer, pair.is_some(), wide.min(960.0));
    let figure = col().key("viewer-figure").items_center().gap(sizes::SPACE_2).child(line).child(bar);
    let mut layer = vec![];
    let name = if viewed.caption.is_empty() { &viewed.name } else { &viewed.caption };
    crate::keys::modal_drawn();
    headless::Dialog::new("viewer")
        .open(true)
        .label(name.clone())
        .content(figure.focus_return(viewer.back.clone()))
        .scrim(el().fill(c.overlay_strong))
        .on_close_handler(rune::TxHandler::new(|app: &mut Snowkite, _: &mut Tx| close(app)))
        .build(&mut layer);
    Some(el().key("viewer-layer").absolute(0.0, 0.0).w_full().h_full().children(layer))
}

/// The two pictures of a gallery when they are of the same proportions, and can be laid one over the other.
fn pair(app: &Snowkite, viewer: &Viewer) -> Option<[Image; 2]> {
    let [Viewed { source: Source::Server(first), kind: Kind::Picture, .. }, Viewed { source: Source::Server(second), kind: Kind::Picture, .. }] = &viewer.gallery[..] else {
        return None;
    };
    let mut pictures = app.media.pictures.borrow_mut();
    let mut here = |path| match pictures.get(app, path) {
        Shown::Here(image, _) => Some(image),
        _ => None,
    };
    // both are asked for at once
    let (first, second) = (here(first), here(second));
    let pair = [first?, second?];
    let ratios = pair.each_ref().map(|image| image.size().map(|[width, height]| width as f32 / height.max(1) as f32));
    let [Some(first), Some(second)] = ratios else { return None };
    ((first / second - 1.0).abs() < SAME_RATIO).then_some(pair)
}

fn laid(viewer: &Viewer) -> String {
    let caption = |at: usize| viewer.gallery.get(at).map_or("", |viewed| &viewed.caption);
    (t().session.feed.viewer.overlay_slide)(caption(0), caption(1))
}

/// The second picture over the first, from `at` to the right: the line between them is dragged, or moved by the arrows.
fn overlay_of(app: &Snowkite, viewer: &Viewer, [under, over]: &[Image; 2], at: f32, wide: f32, high: f32) -> El {
    let c = &app.look.theme.colors;
    let size = under.size().unwrap_or([1, 1]).map(|side| side.max(1) as f32);
    let fit = (wide / size[0]).min(high / size[1]).min(1.0);
    let (width, height) = (size[0] * fit, size[1] * fit);
    let left = width * at / 100.0;
    let whole = |image: &Image, left: f32| el().absolute(left, 0.0).size(width, height).pixels_fit(image.pixels(), SurfaceFit::Stretch);
    let over = el().absolute(left, 0.0).size(width - left, height).clip_x().child(whole(over, -left));
    let ring = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.overlay_strong, inset: false };
    let line = el().absolute(left - 1.0, 0.0).size(2.0, height).fill(c.working).box_shadow(ring);
    let pictures = floating(app).size(width, height).cursor(Cursor::ResizeEw).focus_ring(2.0, 2.0, c.focus).child(whole(under, 0.0)).child(over).child(line);
    let slider = headless::slider::Slider::new("viewer-overlaid", at).range(0.0..=100.0).step(1.0).knob_size(0.0).label(laid(viewer));
    slider
        .on_change(|app: &mut Snowkite, at, _| {
            if let Some(shown) = self::viewer(app) {
                shown.overlaid = Some(at);
            }
        })
        .content(pictures)
        .build()
}

/// Under what is shown: its caption, and what can be done with the original. `pair`: its two pictures can be laid over.
fn bar(app: &Snowkite, viewer: &Viewer, pair: bool, width: f32) -> El {
    let viewed = &viewer.viewed;
    let overlaid = pair && viewer.overlaid.is_some();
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
    let said = if overlaid { laid(viewer) } else { viewed.caption.clone() };
    let caption = (!said.is_empty()).then(|| text(said).font(sizes::BODY).color(c.text).wrap().wrap_anywhere().shrink().min_w(0.0));
    let over = pair.then(|| {
        let button = Button::new("viewer-overlay", words.viewer.overlay).pressed(overlaid);
        button
            .on_press(|app: &mut Snowkite, _: &mut Tx| {
                if let Some(shown) = self::viewer(app) {
                    shown.overlaid = if shown.overlaid.is_some() { None } else { Some(50.0) };
                    shown.view = FITTED;
                }
            })
            .build(theme)
    });
    let count = format!("{} / {}", viewer.at + 1, viewer.gallery.len());
    let count = (!overlaid && viewer.gallery.len() > 1).then(|| digits(text(count).key("viewer-count").font(sizes::BODY).color(c.text_muted)));
    let kept = match (&viewed.source, viewed.kind) {
        (Source::Server(path), Kind::Picture | Kind::Video) => {
            let (path, title) = (path.clone(), saved_name(viewed, path));
            let keep = icon_button("viewer-download", words.files.download, icons::download());
            Some(keep.on_press(move |_: &mut Snowkite, tx: &mut Tx| save_as(path.clone(), &title, tx)).build(theme))
        }
        _ => None,
    };
    let button = |name: &str| Button::new("viewer-original", name).tone(Tone::Quiet);
    let original = match &viewed.original {
        Original::Itself => button(words.viewer.original).on_press(|app: &mut Snowkite, tx: &mut Tx| open_original(app, tx)),
        Original::Download { path, title } => {
            let (path, title) = (path.clone(), title.clone());
            button(words.files.download).on_press(move |_: &mut Snowkite, tx: &mut Tx| save_as(path.clone(), &title, tx))
        }
        Original::Link { href, label } => {
            let href = href.clone();
            button(label).on_press(move |_: &mut Snowkite, tx: &mut Tx| {
                if is_safe_url(&href) {
                    // refused by the system: the button stays
                    let _ = tx.open_url(&href);
                }
            })
        }
    };
    // a file not sent yet has no address: only a picture can be handed over
    let nowhere = viewed.original == Original::Itself && matches!(&viewed.source, Source::Here(bytes) if picture_end(bytes).is_none());
    let elsewhere =
        viewer.page.unplayable.then(|| Button::new("viewer-elsewhere", words.viewer.original).on_press(|app: &mut Snowkite, tx: &mut Tx| play_elsewhere(app, tx)).build(theme));
    line.children(caption).children(over).children(count).children(elsewhere).children(kept).children((!nowhere).then(|| original.build(theme)))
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

/// The film in the system's own player, which may know it.
fn play_elsewhere(app: &mut Snowkite, tx: &mut Tx) {
    let Some(viewer) = &app.media.viewer else { return };
    // only what is a film or a sound by its name: the system would run some others
    if !matches!(preview_of(&viewer.viewed.name), Some(Preview::Video | Preview::Audio)) {
        return;
    }
    let copy = Copy::new(&viewer.fetch.bytes(), &format!("file.{}", extension(&viewer.viewed.name))).map(Copy::leave).map_err(|error| error.to_string());
    if let Err(why) = copy.and_then(|file| tx.open_path(file).map_err(|error| error.to_string())) {
        app.warn(&why, tx);
    }
}

/// The file itself: a picture in the system's own viewer, a page or a PDF in a window of the app, the rest to be kept.
fn open_original(app: &mut Snowkite, tx: &mut Tx) {
    let Some(viewer) = &app.media.viewer else { return };
    if let (Kind::Picture, Fetch::Here(bytes)) = (viewer.viewed.kind, &viewer.fetch)
        && let Some(end) = picture_end(bytes)
    {
        let opened =
            Copy::new(bytes, &format!("picture.{end}")).map(Copy::leave).map_err(|error| error.to_string()).and_then(|file| tx.open_path(file).map_err(|error| error.to_string()));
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
fn floating(app: &Snowkite) -> El {
    app.look.theme.overlay.iter().fold(el().radius(sizes::RADIUS_MD), |shown, shadow| shown.box_shadow(*shadow))
}

/// Words in the place of what cannot be shown yet, or at all.
fn note(app: &Snowkite, words: &str, width: f32) -> El {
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

fn state(app: &Snowkite, viewer: &Viewer, width: f32) -> El {
    let words = &t().session.feed.viewer;
    note(app, if viewer.failed() { words.unreadable } else { words.loading }, width)
}

fn viewer(app: &mut Snowkite) -> Option<&mut Viewer> {
    app.media.viewer.as_mut()
}

/// A picture that zooms where the pointer is: the wheel or a pinch zooms, a drag moves it once zoomed, a click goes from
/// fitted to zoomed and back.
fn picture(app: &Snowkite, shown: &Viewer, wide: f32, high: f32) -> El {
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
        .on_wheel(|app: &mut Snowkite, event: WheelEvent, _: &mut Tx| {
            if let Some(shown) = viewer(app) {
                shown.view = shown.view.zoomed([event.x, event.y], shown.view.scale * (event.dy * 0.002).exp());
            }
            true
        })
        .on_magnify(|app: &mut Snowkite, event: MagnifyEvent, _: &mut Tx| {
            if let Some(shown) = viewer(app) {
                shown.view = shown.view.zoomed([event.x, event.y], shown.view.scale * (1.0 + event.delta));
            }
            true
        })
        .on_drag(|app: &mut Snowkite, drag: &mut Drag, _: &mut Tx| {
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
fn web(app: &Snowkite, viewer: &Viewer, width: f32, height: f32) -> El {
    if viewer.page.unplayable {
        let words = &t().session.feed;
        let film = preview_of(&viewer.viewed.name) != Some(Preview::Audio);
        return note(app, if film { words.viewer.no_video } else { words.files.unplayable }, width);
    }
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
        .on_layout_tx(|app: &mut Snowkite, [_, _, width, height], tx| {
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
fn sheet(app: &Snowkite, viewer: &Viewer, width: f32, height: f32) -> El {
    let Some(words) = &viewer.text else { return state(app, viewer, width) };
    let c = &app.look.theme.colors;
    let inside = if matches!(viewer.viewed.kind, Kind::Markdown | Kind::Code | Kind::Table) {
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
        .items_start()
        .scroll(ScrollSpec::default())
        .child(body)
}

#[cfg(test)]
#[path = "viewer_tests.rs"]
pub(super) mod tests;
