//! The pictures and files that go with the next message (`src/command/useAttachments.ts`, `Attachments.tsx`): pasted,
//! dropped or chosen. A picture goes in the message, shrunk; any other file goes to the server at once, and the message
//! names it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rune::{ClipboardContent, Cursor, Cx, El, FileDialogOptions, Image, ImageCache, SurfaceFit, Tx, Waker, el, row, text};
use rune_kit::headless;
use serde_json::{Value, json};
use snowkite_core::help::images::{MAX_IMAGES, PNG_LIMIT_BYTES, fit};
use snowkite_core::net::files::{Answer, Failure, Uploaded, attachment, uploaded};
use snowkite_core::protocol::{ImageUpload, MachineState};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::rewind::Attached;
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::state::workspace::files::{Preview, preview_of};
use snowkite_core::words::t;

use crate::kit::ring;
use crate::kit::shown::beat;
use crate::screens::new_session;
use crate::screens::shared::media::{Kind, Original, Source, Viewed, open, reading};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// Files a message takes besides its pictures, as on the server (server/common/src/files/guard/uploads.rs).
pub(super) const MAX_FILES: usize = 10;
/// How often an answer is looked for.
const LOOK: Duration = Duration::from_millis(30);

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(super) struct Files {
    items: Vec<File>,
    coming: Vec<Coming>,
    /// files are dragged over the box, or over the window it is in
    over: Option<Over>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Over {
    Box,
    Window,
}

pub(super) struct File {
    pub(super) id: u64,
    name: String,
    what: What,
}

impl File {
    /// The file as it is remembered while its message is held.
    pub fn kept(&self) -> Value {
        match &self.what {
            What::Picture { upload, .. } => json!({ "name": self.name, "media": upload.media_type.as_str(), "data": upload.data }),
            What::Sent { upload, path, .. } => json!({ "name": self.name, "upload": upload, "path": path }),
        }
    }

    pub fn number(&self) -> u64 {
        self.id
    }
}

enum What {
    Picture {
        upload: ImageUpload,
        bytes: Arc<[u8]>,
        image: Image,
    },
    /// `on`: the computer that has it; none: this one
    Sent {
        upload: String,
        path: PathBuf,
        on: Option<String>,
        /// in bytes; 0 for one sent before, whose size is not said
        size: u64,
    },
}

/// A picture being shrunk or a file being sent: the message waits for it.
struct Coming {
    id: u64,
    name: String,
    path: Option<PathBuf>,
    step: Step,
    /// what it is, when it is one put back from the last start
    again: Option<Value>,
    /// the computer it is being sent to
    on: Option<String>,
}

enum Step {
    /// one sent before, read again from the server: its number there when it is no picture
    Read(Answer<Vec<u8>>, Option<String>),
    Picture(Receiver<Option<What>>),
    Upload(Answer<Uploaded>),
}

impl Files {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn preparing(&self) -> bool {
        !self.coming.is_empty()
    }

    /// What the message says of them: the pictures themselves, the numbers of the files.
    pub fn sent(&self) -> (Vec<ImageUpload>, Vec<String>) {
        let mut sent = (vec![], vec![]);
        for item in &self.items {
            match &item.what {
                What::Picture { upload, .. } => sent.0.push(upload.clone()),
                What::Sent { upload, .. } => sent.1.push(upload.clone()),
            }
        }
        sent
    }

    pub fn take(&mut self) -> Vec<File> {
        std::mem::take(&mut self.items)
    }

    pub fn put_back(&mut self, files: Vec<File>) {
        self.items.extend(files);
        self.items.sort_by_key(|item| item.id);
    }

    pub fn remove(&mut self, numbers: &[u64]) {
        self.items.retain(|item| !numbers.contains(&item.id));
        self.coming.retain(|item| !numbers.contains(&item.id));
    }

    /// Those of these numbers, as they are remembered.
    pub fn kept(&self, numbers: &[u64]) -> Vec<Value> {
        let mut kept: Vec<(u64, Value)> = self.items.iter().map(|item| (item.id, item.kept())).collect();
        kept.extend(self.coming.iter().filter_map(|coming| Some((coming.id, coming.again.clone()?))));
        kept.retain(|(number, _)| numbers.contains(number));
        kept.into_iter().map(|(_, kept)| kept).collect()
    }

    /// Files remembered from the last start, with the numbers they have now.
    pub fn restore(&mut self, kept: Vec<Value>, waker: Option<Waker>) -> Vec<u64> {
        let restored = kept.into_iter().filter_map(|kept| {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let word = |key: &str| kept[key].as_str().map(str::to_owned);
            let name = word("name")?;
            if let Some(upload) = word("upload") {
                self.items.push(File { id, name, what: What::Sent { upload, path: word("path").unwrap_or_default().into(), on: None, size: 0 } });
            } else {
                let bytes = STANDARD.decode(word("data")?).ok()?;
                let step = Step::Picture(prepare(From::Png(bytes.into()), word("media")?, waker.clone()));
                self.coming.push(Coming { id, name, path: None, step, again: Some(kept), on: None });
            }
            Some(id)
        });
        restored.collect()
    }

    pub fn pictures(&self) -> Vec<u64> {
        self.items.iter().filter(|item| matches!(item.what, What::Picture { .. })).map(|item| item.id).collect()
    }

    pub fn numbers(&self) -> Vec<u64> {
        self.items.iter().map(|item| item.id).collect()
    }
}

/// Where a file to add comes from.
pub enum From {
    Path(PathBuf),
    /// it was sent with a message that comes back in the field
    Server(Attached),
    /// a picture that is no file
    Png(Arc<[u8]>),
    /// the same, with a name of its own
    Named(String, Arc<[u8]>),
}

impl std::convert::From<PathBuf> for From {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

/// A PNG under its name.
impl std::convert::From<(String, Vec<u8>)> for From {
    fn from((name, png): (String, Vec<u8>)) -> Self {
        Self::Named(name, png.into())
    }
}

/// What a picture the server kept is, by its name.
fn picture_type(name: &str) -> &'static str {
    media_type(Path::new(name)).unwrap_or("image/png")
}

/// Whether a browser takes a file of this name for a picture it can redraw. The others (a camera's RAW, an SVG) go as files.
fn media_type(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

/// Gives the numbers of those taken.
pub(super) fn add(app: &mut Snowkite, id: &str, files: Vec<From>, tx: &mut Tx) -> Vec<u64> {
    let mut taken = vec![];
    // a file added keeps its tab
    app.act(tx, |desk| desk.keep_tab(id));
    let words = &t().composer.attachments;
    let mut said = vec![];
    let on = computer(app, id);
    let waiting = &app.message_box.draft(id).files;
    let (coming_pictures, coming_files) = waiting.coming.iter().fold((0, 0), |(pictures, files), one| match one.step {
        Step::Picture(_) | Step::Read(_, None) => (pictures + 1, files),
        Step::Upload(_) | Step::Read(_, Some(_)) => (pictures, files + 1),
    });
    let here = waiting.items.iter().filter(|item| matches!(item.what, What::Picture { .. })).count();
    let mut picture_room = MAX_IMAGES.saturating_sub(here + coming_pictures);
    let mut file_room = MAX_FILES.saturating_sub(waiting.items.len() - here + coming_files);
    let (mut many, mut many_files) = (false, false);
    for from in files {
        // numbered now: they stay in the order they were added, whichever is ready first
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let (name, path) = match &from {
            From::Path(path) => (path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(), Some(path.clone())),
            From::Png(_) => (words.screenshot_name.to_owned(), None),
            From::Named(name, _) => (name.clone(), None),
            From::Server(Attached::Picture(name) | Attached::File { name, .. }) => (name.clone(), None),
        };
        let media = match &from {
            From::Path(path) => media_type(path),
            From::Png(_) => Some("image/png"),
            From::Named(name, _) => Some(picture_type(name)),
            From::Server(Attached::Picture(name)) => Some(picture_type(name)),
            From::Server(Attached::File { .. }) => None,
        };
        let read = match &from {
            From::Server(Attached::Picture(name)) => Some((attachment(id, name), None)),
            From::Server(Attached::File { id: upload, .. }) => Some((uploaded(id, upload), Some(upload.clone()))),
            _ => None,
        };
        // read again whole, as the page does: a file the server no longer has is said now, not once it was sent
        let read = read.map(|(address, upload)| app.link.as_ref().map(|link| Step::Read(link.fetch(address), upload)));
        let step = if let Some(media) = media {
            if picture_room == 0 {
                many = true;
                continue;
            }
            picture_room -= 1;
            match read {
                Some(Some(read)) => read,
                Some(None) => {
                    said.push((words.unreadable)(&name));
                    continue;
                }
                None => Step::Picture(prepare(from, media.to_owned(), app.waker.clone())),
            }
        } else {
            if file_room == 0 {
                many_files = true;
                continue;
            }
            file_room -= 1;
            let sending = read.unwrap_or_else(|| path.clone().and_then(|path| upload(app, on.as_deref(), path)).map(Step::Upload));
            let Some(sending) = sending else {
                said.push((words.unreadable)(&name));
                continue;
            };
            sending
        };
        app.message_box.draft(id).files.coming.push(Coming { id: number, name, path, step, again: None, on: on.clone() });
        taken.push(number);
    }
    if many {
        said.push((words.too_many)(MAX_IMAGES as f64));
    }
    if many_files {
        said.push((words.too_many_files)(MAX_FILES as f64));
    }
    for words in said {
        app.act(tx, |desk| desk.toast(ToastKind::Error, &words));
    }
    tx.wake_after(LOOK);
    taken
}

/// The computer the message of `id` is for: that of its session, or the one picked in the launcher.
fn computer(app: &Snowkite, id: &str) -> Option<String> {
    match id {
        LAUNCHER_DRAFT => new_session::computer(app),
        _ => machine_of(id).map(str::to_owned),
    }
}

fn upload(app: &Snowkite, on: Option<&str>, path: PathBuf) -> Option<Answer<Uploaded>> {
    Some(app.link.as_ref()?.upload(path, on))
}

/// The computer picked in the launcher changed: what another one has is sent to this one, and the message waits for it.
/// A session never moves: what its message holds is already where it runs.
pub fn follow_computer(app: &mut Snowkite, tx: &mut Tx) {
    let id = LAUNCHER_DRAFT;
    let on = computer(app, id);
    if on.as_deref().is_some_and(|on| app.state.store.machine(on).is_none_or(|machine| machine.listed.state != MachineState::Online)) {
        return;
    }
    let Some(draft) = app.message_box.drafts.get_mut(id) else { return };
    let (moving, staying): (Vec<File>, Vec<File>) =
        std::mem::take(&mut draft.files.items).into_iter().partition(|item| matches!(&item.what, What::Sent { on: there, .. } if *there != on));
    draft.files.items = staying;
    for item in moving {
        let What::Sent { path, .. } = item.what else { continue };
        match upload(app, on.as_deref(), path.clone()) {
            Some(answer) => {
                let coming = Coming { id: item.id, name: item.name, path: Some(path), step: Step::Upload(answer), again: None, on: on.clone() };
                app.message_box.draft(id).files.coming.push(coming);
                tx.wake_after(LOOK);
            }
            None => {
                let why = not_taken(app, on.as_deref(), &item.name, None);
                app.act(tx, |desk| desk.toast(ToastKind::Error, &why));
            }
        }
    }
}

/// Reads, shrinks and encodes a picture on a thread of its own; nothing when it is no picture after all.
fn prepare(from: From, media: String, waker: Option<Waker>) -> Receiver<Option<What>> {
    let (done, waiting) = channel();
    std::thread::spawn(move || {
        let bytes = match from {
            From::Path(path) => std::fs::read(path).ok().map(Into::into),
            From::Png(bytes) | From::Named(_, bytes) => Some(bytes),
            From::Server(_) => None,
        };
        // the window may be closed since: nobody waits any more
        let _ = done.send(bytes.and_then(|bytes| picture(bytes, &media)));
        if let Some(wake) = waker {
            wake();
        }
    });
    waiting
}

fn picture(bytes: Arc<[u8]>, media: &str) -> Option<What> {
    // each picture has its own: they are few, and gone with their message
    let images = ImageCache::new(Arc::new(|| {}));
    let image = images.load(bytes.clone());
    let [width, height] = *image.wait().ok().as_ref()?;
    let Some((mut width, mut height)) = fit(width, height, media, bytes.len()) else {
        let upload = ImageUpload { media_type: media.into(), data: STANDARD.encode(&bytes) };
        return Some(What::Picture { upload, bytes, image });
    };
    // Eight of them, with the longest text, stay under the 32 MB the server takes in one message (server/src/web/http/upgrade.rs).
    // ponytail: no JPEG encoder at hand, where the page makes one of what is heavier: it is drawn smaller, still a PNG.
    // With one, a photo would keep its 1568 points.
    loop {
        let smaller = images.load_resized(bytes.clone(), [width as f32, height as f32], 1.0, SurfaceFit::Stretch);
        smaller.wait().ok()?;
        let png: Arc<[u8]> = smaller.pixels().to_png().ok()?.into();
        if png.len() <= PNG_LIMIT_BYTES {
            let upload = ImageUpload { media_type: "image/png".into(), data: STANDARD.encode(&png) };
            return Some(What::Picture { upload, bytes: png, image: smaller });
        }
        let less = |side: u32| (side * 4 / 5).max(1);
        (width, height) = (less(width), less(height));
    }
}

/// Takes what is ready; true when something is.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    // a tab with a file waiting is not one left alone
    let holding = app.message_box.drafts.iter().filter(|(_, draft)| !draft.files.is_empty() || draft.files.preparing());
    app.state.desk.holds_files(holding.map(|(id, _)| id.clone()).collect());
    let mut settled = vec![];
    let mut waits = false;
    for (id, draft) in &mut app.message_box.drafts {
        for mut coming in std::mem::take(&mut draft.files.coming) {
            let mut picture = None;
            let answer = match &mut coming.step {
                Step::Read(answer, upload) => match answer.try_recv() {
                    Ok(None) => None,
                    Ok(Some(Ok(bytes))) => match upload.take() {
                        Some(upload) => Some(Ok(What::Sent { upload, path: PathBuf::new(), on: coming.on.clone(), size: 0 })),
                        None => {
                            picture = Some(bytes);
                            None
                        }
                    },
                    Ok(Some(Err(failure))) => Some(Err(Some(failure))),
                    Err(_) => Some(Err(Some(Failure::Unreachable))),
                },
                Step::Picture(done) => match done.try_recv() {
                    Err(TryRecvError::Empty) => None,
                    done => Some(done.ok().flatten().ok_or(None)),
                },
                Step::Upload(answer) => match answer.try_recv() {
                    Ok(None) => None,
                    Ok(Some(Ok(uploaded))) => {
                        Some(Ok(What::Sent { upload: uploaded.id, path: coming.path.clone().unwrap_or_default(), on: coming.on.clone(), size: uploaded.size }))
                    }
                    Ok(Some(Err(failure))) => Some(Err(Some(failure))),
                    Err(_) => Some(Err(Some(Failure::Unreachable))),
                },
            };
            if let Some(bytes) = picture {
                coming.step = Step::Picture(prepare(From::Png(bytes.into()), picture_type(&coming.name).to_owned(), app.waker.clone()));
            }
            match answer {
                None => {
                    waits = true;
                    draft.files.coming.push(coming);
                }
                Some(answer) => settled.push((id.clone(), coming, answer)),
            }
        }
    }
    if waits {
        tx.wake_after(LOOK);
    }
    let changed = !settled.is_empty();
    let launcher = settled.iter().any(|(id, ..)| id == LAUNCHER_DRAFT);
    for (id, coming, answer) in settled {
        match answer {
            Ok(what) => app.message_box.draft(&id).files.put_back(vec![File { id: coming.id, name: coming.name, what }]),
            Err(failure) => {
                // no picture this can draw: it still goes, as a file
                let again = coming.path.clone().filter(|_| failure.is_none()).and_then(|path| upload(app, coming.on.as_deref(), path));
                if let Some(answer) = again {
                    app.message_box.draft(&id).files.coming.push(Coming { step: Step::Upload(answer), ..coming });
                    tx.wake_after(LOOK);
                    continue;
                }
                let sent_to = coming.on.as_deref().filter(|_| !matches!(coming.step, Step::Read(..)));
                let why = not_taken(app, sent_to, &coming.name, failure.as_ref());
                app.act(tx, |desk| desk.toast(ToastKind::Error, &why));
            }
        }
    }
    // another computer may have been picked while they were on their way
    if launcher {
        follow_computer(app, tx);
    }
    changed
}

fn not_taken(app: &Snowkite, on: Option<&str>, name: &str, failure: Option<&Failure>) -> String {
    let words = &t().composer.attachments;
    if failure == Some(&Failure::TooBig) {
        return (words.too_big)(name);
    }
    match on {
        Some(machine) => (words.not_sent)(name, app.state.store.machine(machine).map_or(machine, |machine| &machine.listed.name)),
        None => (words.unreadable)(name),
    }
}

/// Files copied, or a picture, are taken; anything else is for the field.
pub(super) fn paste(app: &mut Snowkite, id: &str, content: &ClipboardContent, tx: &mut Tx) -> bool {
    let files: Vec<From> = match (content.files(), content.image()) {
        ([], None) => return false,
        ([], Some(image)) => vec![From::Png(image.png().into())],
        (files, _) => files.iter().cloned().map(From::Path).collect(),
    };
    add(app, id, files, tx);
    true
}

/// Puts what was taken elsewhere in the window in the box of `id`: a PNG under its name, or a file by its path.
pub fn attach(app: &mut Snowkite, id: &str, file: impl Into<From>, tx: &mut Tx) {
    add(app, id, vec![file.into()], tx);
}

/// The same, giving its number there to take it away later; none when it was refused.
pub fn attach_numbered(app: &mut Snowkite, id: &str, file: impl Into<From>, tx: &mut Tx) -> Option<u64> {
    add(app, id, vec![file.into()], tx).pop()
}

/// Asks which files to attach.
pub fn choose(id: &str, tx: &mut Tx) {
    let id = id.to_owned();
    tx.open_files(FileDialogOptions::default(), move |app: &mut Snowkite, result, tx| match result {
        Ok(Some(paths)) => {
            add(app, &id, paths.into_iter().map(From::Path).collect(), tx);
            super::focus(app, &id, tx);
        }
        Ok(None) => {}
        Err(error) => app.warn(&error.to_string(), tx),
    });
}

/// `el` takes the files dropped on it for the box of `id`.
fn drops(el: El, id: &str, part: Over) -> El {
    let (dropped, over) = (id.to_owned(), id.to_owned());
    el.on_drop_files(move |app: &mut Snowkite, paths, tx| {
        app.message_box.draft(&dropped).files.over = None;
        add(app, &dropped, paths.iter().cloned().map(From::Path).collect(), tx);
        super::focus(app, &dropped, tx);
    })
    .on_drop_hover(move |app: &mut Snowkite, on, _| app.message_box.draft(&over).files.over = on.then_some(part))
}

/// Where what is dragged over a box can be dropped: over the whole of what it is laid in.
pub fn drop_overlay(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    taking(app, el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)), id, Over::Window)
}

/// `el` takes the files dropped on it, and says so while some are dragged over it.
pub(super) fn taking(app: &Snowkite, el: El, id: &str, part: Over) -> El {
    let over = app.message_box.drafts.get(id).and_then(|draft| draft.files.over) == Some(part);
    drops(el, id, part).children(over.then(|| drop_here(&app.look.theme)))
}

fn drop_here(theme: &Theme) -> El {
    let (c, words) = (&theme.colors, t().composer.attachments.drop);
    let edge = 8.0;
    el().pin(Some(edge), Some(edge), Some(edge), Some(edge))
        .center()
        .radius(sizes::RADIUS_MD)
        .border(2.0, c.accent)
        .border_dash(6.0, 4.0)
        .fill(c.floor.alpha(0.82))
        .role("status")
        .label(words)
        .child(text(words).font(sizes::STRONG).color(c.text).a11y_hidden())
}

const SIDE: f32 = 56.0;

/// The files waiting to go: the pictures as thumbnails, opened large, the others by name, each with its cross.
pub fn strip(app: &Snowkite, id: &str) -> Option<El> {
    let files = &app.message_box.drafts.get(id)?.files;
    let shown_apart: Vec<u64> = app.state.thread.quotes.of(id).iter().filter_map(|quote| quote.picture).collect();
    let mut items = files.items.iter().filter(|item| !shown_apart.contains(&item.id)).peekable();
    if items.peek().is_none() && files.coming.is_empty() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.attachments;
    let tile = || el().w_fit().h(SIDE).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2);
    let items = items.map(|item| {
        let key = format!("file-{}", item.id);
        let shown = match &item.what {
            What::Picture { image, .. } => el().size(SIDE, SIDE).pixels_fit(image.pixels(), SurfaceFit::Fill),
            What::Sent { .. } => named(item, theme),
        };
        let cross = {
            let (id, number) = (id.to_owned(), item.id);
            let body = el().size(18.0, 18.0).center().radius(sizes::RADIUS_SM).fill(c.shade_3).cursor(Cursor::Pointer);
            let body = ring(body.child(icons::sized(icons::close(), sizes::ICON_XS).color(c.text)), theme).help(words.remove).key(format!("file-off-{number}"));
            let button = headless::Button::new(body).label((words.remove_label)(&item.name));
            button.on_press(move |app: &mut Snowkite, _: &mut Tx| app.message_box.draft(&id).files.items.retain(|item| item.id != number)).build().pin(
                None,
                Some(4.0),
                Some(4.0),
                None,
            )
        };
        tile().key(format!("{key}-tile")).role("listitem").child(opened(id, shown, key, item, theme)).child(cross)
    });
    let coming = files.preparing().then(|| {
        let tile = tile().key("file-coming").w(SIDE).role("listitem").label(words.preparing);
        if app.look.choice().reduce_motion { tile } else { tile.looping(beat(0.0)) }
    });
    Some(row().key("box-files").w_full().pt(12.0).px(12.0).gap(8.0).scroll_x().role("list").label(words.label).children(items).children(coming))
}

/// A picture waiting to go, whole in a box of this size and opened large; none while it is not ready.
pub fn thumbnail(app: &Snowkite, id: &str, number: u64, (width, height): (f32, f32)) -> Option<El> {
    let item = app.message_box.drafts.get(id)?.files.items.iter().find(|item| item.id == number)?;
    let What::Picture { image, .. } = &item.what else { return None };
    let shown = el().size(width, height).pixels_fit(image.pixels(), SurfaceFit::Fit);
    Some(opened(id, shown, format!("file-{number}"), item, &app.look.theme))
}

fn named(item: &File, theme: &Theme) -> El {
    let c = &theme.colors;
    let icon = match preview_of(&item.name) {
        Some(Preview::Video | Preview::Audio) => icons::play(),
        Some(Preview::Pdf) => icons::file_text(),
        _ => icons::file(),
    };
    let name = text(item.name.clone()).font(sizes::SMALL).color(c.text_secondary).truncate().shrink().min_w(0.0);
    row().h_full().max_w(224.0).items_center().gap(8.0).pl(12.0).pr(32.0).child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(name)
}

/// A press on what the viewer can show opens it large.
fn opened(id: &str, shown: El, key: String, item: &File, theme: &Theme) -> El {
    let kind = match &item.what {
        What::Picture { .. } => Kind::Picture,
        What::Sent { size, .. } => match reading(&item.name, *size) {
            Some(kind) => kind,
            None => return shown.key(key).help(item.name.clone()),
        },
    };
    let (name, back) = (item.name.clone(), key.clone());
    let from = match &item.what {
        What::Picture { bytes, .. } => Ok(bytes.clone()),
        What::Sent { path, upload, .. } => Err((path.clone(), uploaded(id, upload))),
    };
    let label = if kind == Kind::Picture { t().session.feed.image_title.to_owned() } else { item.name.clone() };
    let press = move |app: &mut Snowkite, tx: &mut Tx| {
        // ponytail: read whole on the drawing thread, 200 MB at most from this computer's disk; a thread if that shows
        let source = match from.clone() {
            Ok(bytes) => Source::Here(bytes),
            // it came back with its message: only the server has it
            Err((path, there)) if path.as_os_str().is_empty() => Source::Server(there),
            Err((path, _)) => match std::fs::read(path) {
                Ok(bytes) => Source::Here(bytes.into()),
                Err(_) => return app.act(tx, |desk| desk.toast(ToastKind::Error, &(t().composer.attachments.unreadable)(&name))),
            },
        };
        let viewed = Viewed { source, name: name.clone(), kind, caption: name.clone(), original: Original::Itself, back: back.clone() };
        open(app, viewed, tx);
    };
    headless::Button::new(ring(shown.cursor(Cursor::ZoomIn), theme).help(label.clone()).key(key)).label(label).on_press(press).build()
}
