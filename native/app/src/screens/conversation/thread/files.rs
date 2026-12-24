//! The files of a conversation: those a session sent, those the user sent with a message, and the pages published on
//! claude.ai (`SentFileView`, `UploadedFileView`, `ArtifactCard` of `src/command/Feed.tsx`).

use atrium_core::help::format;
use atrium_core::help::links::is_safe_url;
use atrium_core::net::files::{attachment, download, uploaded};
use atrium_core::protocol::{SentFile, UploadedFile};
use atrium_core::state::list::labels::locale;
use atrium_core::state::workspace::files::{Preview, preview_of};
use atrium_core::words::t;
use rune::{Color, Cursor, El, Shadow, SurfaceFit, TextStyle, Tx, col, el, row, text};

use crate::desktop::files::save_as;
use crate::kit::{digits, icon_button, ring};
use crate::screens::pages;
use crate::screens::shared::media::{self, Kind, Original, Source, Viewed};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// A text file bigger than this is only offered for download: the viewer would choke on it.
const MAX_READ_BYTES: u64 = 5_000_000;
/// The endings read as text (`TEXT_EXTENSIONS`, shared/protocol.ts).
const TEXT: [&str; 10] = ["md", "markdown", "txt", "log", "csv", "tsv", "json", "yaml", "yml", "toml"];

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, end)| end.to_lowercase()).unwrap_or_default()
}

/// A file one only knows the kept name of.
pub(super) fn from_name(stored: &str) -> SentFile {
    let kind = preview_of(stored);
    SentFile { title: stored.to_owned(), stored: Some(stored.to_owned()), image: kind == Some(Preview::Image), video: kind == Some(Preview::Video), ..SentFile::default() }
}

fn edge(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// The colours of the tile of a file, by what it holds: behind its icon, then the icon's.
fn tone(theme: &Theme, extension: &str) -> (Color, Color) {
    let c = &theme.colors;
    let tone = match extension {
        "pdf" | "doc" | "docx" | "pages" | "key" | "ppt" | "pptx" => c.error,
        "csv" | "xls" | "xlsx" | "numbers" | "tsv" | "json" | "sql" => c.reply,
        "zip" | "gz" | "tar" | "rar" | "7z" | "dmg" | "pkg" | "exe" | "ipa" | "apk" => c.permission,
        _ => return (c.accent_soft, c.accent),
    };
    (tone.alpha(0.16), tone)
}

/// What a card does when it is pressed.
enum Press {
    Nothing,
    Open(Viewed),
    /// asks where to save it: its address, its name
    Save(String, String),
}

/// A file as a card: its icon, its name, its kind and size.
fn card(app: &Atrium, key: &str, name: El, title: &str, size: Option<u64>, icon: El, press: Press) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.files;
    let missing = matches!(press, Press::Nothing);
    let ending = extension(title);
    let (behind, ink) = if missing { (c.tint_2, c.text_muted) } else { tone(theme, &ending) };
    let meta = if missing {
        words.missing.to_owned()
    } else {
        [Some(ending.to_uppercase()).filter(|ending| !ending.is_empty()), size.map(|size| format::size(locale(), size))].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    };
    let tile = row().size(36.0, 36.0).radius(sizes::RADIUS_SM).items_center().justify_center().fill(behind).child(icons::sized(icon, sizes::ICON_MD).color(ink));
    let named =
        name.font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * 1.25)).color(if missing { c.text_muted } else { c.text }).wrap().wrap_anywhere().max_lines(2);
    let about = digits(text(meta.clone()).font(sizes::CAPTION).color(c.text_muted)).truncate();
    let body = row()
        .key(key.to_owned())
        .w_full()
        .max_w(sizes::MEDIA_WIDTH)
        .min_h(48.0)
        .pl(6.0)
        .py(6.0)
        .pr(sizes::SPACE_3)
        .gap(10.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .box_shadow(edge(c.tint_2))
        .hover_group()
        .child(tile)
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(named).child(about));
    let said = format!("{title}, {meta}");
    match press {
        Press::Nothing => body.role("group").label(said).help(words.missing),
        Press::Open(viewed) => pressed(body, theme, said, words.open).on_press(move |app: &mut Atrium, tx: &mut Tx| media::open(app, viewed.clone(), tx)),
        Press::Save(address, title) => pressed(body, theme, said, words.download)
            .on_press(move |_: &mut Atrium, tx: &mut Tx| save_as(address.clone(), &title, tx))
            .child(icons::sized(icons::download(), sizes::ICON_MD).color(c.text_muted).group_color(c.text)),
    }
}

fn pressed(body: El, theme: &Theme, name: String, help: &str) -> El {
    ring(body.role("button").label(name).help(help.to_owned()).focusable(true).cursor(Cursor::Pointer).fill(theme.colors.node).hover_fill(theme.colors.head_active), theme)
}

/// How large a picture is, from the element that shows it: the shared pictures do not say it otherwise.
fn size_of(shown: &El) -> Option<(f32, f32)> {
    let (wide, tall) = shown.vis.cold.pixels.as_ref()?.size();
    (wide > 0 && tall > 0).then_some((wide as f32, tall as f32))
}

/// A picture in the thread, opened in large.
fn image(app: &Atrium, key: &str, path: &str, name: &str, caption: &str, among: bool) -> El {
    let c = &app.look.theme.colors;
    let viewed = Viewed {
        source: Source::Server(path.to_owned()),
        name: name.to_owned(),
        kind: Kind::Picture,
        caption: if caption.is_empty() { name } else { caption }.to_owned(),
        original: Original::Itself,
        back: key.to_owned(),
    };
    let shown = media::picture(app, path, name, if among { SurfaceFit::Fill } else { SurfaceFit::Fit });
    // the frame of a picture not here yet is the one of a screen
    let (wide, tall) = shown.as_ref().and_then(size_of).unwrap_or((sizes::MEDIA_WIDTH, sizes::MEDIA_WIDTH / 1.6));
    let scale = if among { 144.0 / tall } else { (320.0 / tall).min(1.0) };
    let width = (wide * scale).min(sizes::MEDIA_WIDTH);
    let frame = el()
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .help(t().session.feed.files.open)
        .focusable(true)
        .cursor(Cursor::ZoomIn)
        .w_full()
        .max_w(width)
        .aspect_ratio(if among { width / 144.0 } else { wide / tall })
        .radius(sizes::RADIUS_MD)
        .clip_rounded(sizes::RADIUS_MD)
        .fill(c.canvas)
        .border(1.0, c.line)
        .hover_border(c.accent)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| media::open(app, viewed.clone(), tx))
        .children(shown);
    ring(frame, &app.look.theme)
}

/// A card with a frame to open in large over a line with its name and its buttons.
fn framed(app: &Atrium, key: &str, mark: El, help: &str, title: El, after: Vec<El>, large: Option<Viewed>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let frame = large.map(|large| {
        let name = large.name.clone();
        let open = row()
            .key(format!("{key}-open"))
            .role("button")
            .label((t().session.feed.artifact.open)(&name))
            .help(help.to_owned())
            .focusable(true)
            .cursor(Cursor::ZoomIn)
            .w_full()
            .aspect_ratio(1.6)
            .items_center()
            .justify_center()
            .radius(sizes::RADIUS_SM)
            .fill(c.canvas)
            .hover_border(c.accent)
            .border(1.0, c.tint_1)
            .on_press(move |app: &mut Atrium, tx: &mut Tx| media::open(app, large.clone(), tx))
            .child(mark);
        ring(open, theme)
    });
    let bar = row().w_full().min_h(28.0).pl(6.0).gap(sizes::SPACE_2).items_center().child(title).children(after);
    col()
        .key(key.to_owned())
        .w_full()
        .max_w(sizes::MEDIA_WIDTH)
        .padding(6.0)
        .gap(sizes::SPACE_2)
        .radius(sizes::RADIUS_MD)
        .fill(c.node)
        .box_shadow(edge(c.tint_2))
        .children(frame)
        .child(bar)
}

fn title_of(name: El, theme: &Theme) -> El {
    name.font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(theme.colors.text).truncate().grow(1.0).min_w(0.0)
}

fn save_button(app: &Atrium, key: &str, address: String, title: &str) -> El {
    let title = title.to_owned();
    icon_button(format!("{key}-download"), t().session.feed.files.download, icons::download())
        .on_press(move |_: &mut Atrium, tx: &mut Tx| save_as(address.clone(), &title, tx))
        .build(&app.look.theme)
}

/// The mark in the frame of a page: what it holds shows once it is open.
// ponytail: the page shows a live copy, scaled down. A web view of the system in a list that scrolls would be drawn over
// everything, menus included, and cost a process each.
fn page_mark(app: &Atrium) -> El {
    icons::sized(icons::pages(), 28.0).color(app.look.theme.colors.text_faint)
}

/// A video: nothing of Rune's reads a frame of it here, so its frame has the mark alone.
fn video(app: &Atrium, key: &str, path: String, address: String, name: El, (title, caption): (&str, &str), size: u64) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.files;
    let mark = row().size(48.0, 48.0).radius(24.0).items_center().justify_center().fill(c.overlay_strong).child(icons::sized(icons::play(), sizes::ICON_LG).color(c.text));
    let viewed = Viewed {
        source: Source::Server(path),
        name: title.to_owned(),
        kind: Kind::Video,
        caption: if caption.is_empty() { title } else { caption }.to_owned(),
        original: Original::Download { path: address.clone(), title: title.to_owned() },
        back: format!("{key}-open"),
    };
    let weight = digits(text(format::size(locale(), size)).font(sizes::SMALL).color(c.text_muted));
    framed(app, key, mark, words.play, title_of(name, theme), vec![weight, save_button(app, key, address, title)], Some(viewed))
}

/// The kind of text a file is read as, when it is one and not too big.
fn readable(extension: &str, size: u64) -> Option<Kind> {
    (TEXT.contains(&extension) && size <= MAX_READ_BYTES).then_some(if matches!(extension, "md" | "markdown") { Kind::Markdown } else { Kind::Text })
}

/// A file a session sent. `name`: its name as drawn, with what a search marks in it.
pub(super) fn sent(app: &Atrium, key: &str, session: &str, file: &SentFile, caption: &str, name: Option<El>) -> El {
    let theme = &app.look.theme;
    let title = file.title.as_str();
    let name = name.unwrap_or_else(|| text(title.to_owned()));
    let Some(stored) = file.stored.as_deref() else { return card(app, key, name, title, None, icons::file(), Press::Nothing) };
    let path = attachment(session, stored);
    let address = download(session, stored, title);
    let caption = if caption.is_empty() { title } else { caption };
    let viewed = |kind| Viewed {
        source: Source::Server(path.clone()),
        name: title.to_owned(),
        kind,
        caption: caption.to_owned(),
        original: Original::Download { path: address.clone(), title: title.to_owned() },
        back: key.to_owned(),
    };
    let kind = preview_of(stored);
    // older threads have no mark on their videos: the name they are kept under tells
    if file.video || kind == Some(Preview::Video) {
        return video(app, key, path, address, name, (title, caption), file.size);
    }
    if file.page {
        let large = Viewed { back: format!("{key}-open"), ..viewed(Kind::Page) };
        return framed(app, key, page_mark(app), t().session.feed.artifact.enlarge, title_of(name, theme), vec![save_button(app, key, address, title)], Some(large));
    }
    if file.image {
        return image(app, key, &path, title, caption, false);
    }
    if kind == Some(Preview::Audio) {
        return media::audio_player(app, key, &path, &address, title, file.size);
    }
    match readable(&extension(stored), file.size) {
        Some(kind) => card(app, key, name, title, Some(file.size), icons::file_text(), Press::Open(viewed(kind))),
        None => card(app, key, name, title, Some(file.size), icons::file(), Press::Save(address, title.to_owned())),
    }
}

/// Pictures sent together stand side by side, smaller.
pub(super) fn sent_among(app: &Atrium, key: &str, session: &str, file: &SentFile, caption: &str) -> Option<El> {
    let stored = file.stored.as_deref().filter(|_| file.image && !file.video && !file.page)?;
    Some(image(app, key, &attachment(session, stored), &file.title, caption, true))
}

/// A file the user sent with a message.
pub(super) fn given(app: &Atrium, key: &str, session: &str, file: &UploadedFile, name: El) -> El {
    let path = uploaded(session, &file.id);
    let address = format!("{path}?download");
    let title = file.name.as_str();
    let kind = match preview_of(title) {
        Some(Preview::Video) => return col().w(224.0).child(video(app, key, path, address, name, (title, ""), file.size)),
        Some(Preview::Audio) => return media::audio_player(app, key, &path, &address, title, file.size),
        Some(Preview::Image) => return image(app, key, &path, title, "", false),
        Some(Preview::Pdf) => Some(Kind::Pdf),
        None => readable(&extension(title), file.size),
    };
    let Some(kind) = kind else { return card(app, key, name, title, Some(file.size), icons::file(), Press::Save(address, title.to_owned())) };
    let viewed = Viewed {
        source: Source::Server(path),
        name: title.to_owned(),
        kind,
        caption: title.to_owned(),
        original: Original::Download { path: address, title: title.to_owned() },
        back: key.to_owned(),
    };
    card(app, key, name, title, Some(file.size), icons::file_text(), Press::Open(viewed))
}

/// A page's title: its own, else the end of its address.
pub(super) fn page_title(title: &str, url: &str) -> String {
    if title.is_empty() { format!("claude.ai/…/{}", url.rsplit('/').next().unwrap_or_default().chars().take(8).collect::<String>()) } else { title.to_owned() }
}

fn go(url: &str, tx: &mut Tx) {
    if is_safe_url(url) {
        // refused by the system: the link stays where it is
        let _ = tx.open_url(url);
    }
}

/// A page a session published on claude.ai: Atrium's copy of it to open in large, and its address there.
pub(super) fn published(app: &Atrium, key: &str, session: &str, copy: Option<String>, url: &str, title: &str, name: El) -> El {
    let theme = &app.look.theme;
    let words = &t().session.feed;
    let (session, link, there) = (session.to_owned(), url.to_owned(), url.to_owned());
    let large = copy.map(|path| Viewed {
        source: Source::Server(path),
        name: title.to_owned(),
        kind: Kind::Page,
        caption: title.to_owned(),
        original: Original::Link { href: url.to_owned(), label: words.viewer.on_claude.to_owned() },
        back: format!("{key}-open"),
    });
    let title = row()
        .key(format!("{key}-link"))
        .role("link")
        .label(title.to_owned())
        .help((t().session.detail.open_page)(title))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .grow(1.0)
        .min_w(0.0)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| pages::open_link(app, &session, &link, tx))
        .child(title_of(name, theme));
    let open = icon_button(format!("{key}-there"), words.artifact.on_claude, icons::external_link()).on_press(move |_: &mut Atrium, tx: &mut Tx| go(&there, tx)).build(theme);
    framed(app, key, page_mark(app), words.artifact.enlarge, ring(title, theme), vec![open], large)
}
