//! The files an agent posted in the room, each in its card: opened large, listened to, or kept.
//!
//! `conversation::thread::sent_file` is to draw them for every screen; it needs the frame's context, which a row built
//! while the list is laid out has not.

use atrium_core::help::format::size;
use atrium_core::net::files::{attachment, download};
use atrium_core::protocol::SentFile;
use atrium_core::state::list::labels::locale;
use atrium_core::state::workspace::files::{Preview, preview_of};
use atrium_core::words::t;
use rune::{Color, Cursor, El, SurfaceFit, TextStyle, Tx, col, el, row, text};

use crate::desktop::files::save_as;
use crate::kit::digits;
use crate::screens::shared::media::{Kind, Original, Source, Viewed, audio_player, open, picture};
use crate::theme::{Colors, sizes};
use crate::{Atrium, icons};

/// The room of a picture alone, then of each of several.
const PICTURE: (f32, f32) = (352.0, 240.0);
const PICTURES: (f32, f32) = (216.0, 144.0);
/// A text longer than this is only offered to be kept (`MAX_READ_BYTES`, src/command/Feed.tsx).
const MOST_READ: u64 = 5_000_000;

fn tone(extension: &str, c: &Colors) -> Color {
    match extension {
        "pdf" | "doc" | "docx" | "pages" | "key" | "ppt" | "pptx" => c.error,
        "csv" | "xls" | "xlsx" | "numbers" | "tsv" | "json" | "sql" => c.reply,
        "zip" | "gz" | "tar" | "rar" | "7z" | "dmg" | "pkg" | "exe" | "ipa" | "apk" => c.permission,
        _ => c.accent,
    }
}

/// What a press shows large, when the viewer can.
fn kind(file: &SentFile, stored: &str) -> Option<Kind> {
    if file.video || preview_of(stored) == Some(Preview::Video) {
        return Some(Kind::Video);
    }
    if file.page {
        return Some(Kind::Page);
    }
    if file.image {
        return Some(Kind::Picture);
    }
    // `TEXT_EXTENSIONS`, shared/protocol.ts
    match stored.rsplit_once('.')?.1 {
        _ if file.size > MOST_READ => None,
        "md" | "markdown" => Some(Kind::Markdown),
        "txt" | "log" | "csv" | "tsv" | "json" | "yaml" | "yml" | "toml" => Some(Kind::Text),
        _ => None,
    }
}

pub(super) fn cards(app: &Atrium, key: &str, files: &[SentFile], caption: &str) -> El {
    let pictures = files.iter().filter(|file| file.image).count();
    let cards = files.iter().enumerate().map(|(at, file)| card(app, format!("{key}-{at}"), file, caption, pictures > 1));
    row().w_full().flex_wrap().items_start().gap(sizes::SPACE_2).py(sizes::SPACE_2).children(cards.collect::<Vec<_>>())
}

fn card(app: &Atrium, key: String, file: &SentFile, caption: &str, among: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.files;
    let extension = file.title.rsplit_once('.').map(|(_, extension)| extension.to_lowercase());
    let Some(stored) = file.stored.as_deref() else {
        return face(&key, file, extension.as_deref(), Some(words.missing), icons::file(), false, c).help(words.missing);
    };
    let path = attachment("", stored);
    let kept = download("", stored, &file.title);
    let shown = kind(file, stored);
    if shown.is_none() && preview_of(stored) == Some(Preview::Audio) {
        return audio_player(app, &key, &path, &kept, &file.title, file.size);
    }
    let picks = shown == Some(Kind::Picture);
    let body = if picks {
        let (width, height) = if among { PICTURES } else { PICTURE };
        let ground = el()
            .key(key.clone())
            .size(width, height)
            .max_w_full()
            .radius(sizes::RADIUS_MD)
            .clip_rounded(sizes::RADIUS_MD)
            .fill(c.canvas)
            .border(1.0, c.line)
            .hover_border(c.accent);
        ground.cursor(Cursor::ZoomIn).children(picture(app, &path, &file.title, if among { SurfaceFit::Fill } else { SurfaceFit::Fit }))
    } else {
        let icon = if shown.is_some() { icons::file_text() } else { icons::file() };
        face(&key, file, extension.as_deref(), None, icon, shown.is_none(), c).cursor(Cursor::Pointer).hover_border(c.line)
    };
    let said = match shown {
        Some(Kind::Markdown | Kind::Text) => words.read,
        Some(_) => words.open,
        None => words.download,
    };
    let title = file.title.clone();
    let caption = if caption.is_empty() { title.clone() } else { caption.to_owned() };
    let body = body.role("button").label(title.clone()).description(said).help(said).focusable(true).focus_ring(2.0, 2.0, c.focus);
    body.on_press(move |app: &mut Atrium, tx: &mut Tx| match shown {
        Some(kind) => {
            let original = if picks { Original::Itself } else { Original::Download { path: kept.clone(), title: title.clone() } };
            open(app, Viewed { source: Source::Server(path.clone()), name: title.clone(), kind, caption: caption.clone(), original, back: key.clone() }, tx);
        }
        None => save_as(kept.clone(), &title, tx),
    })
}

fn face(key: &str, file: &SentFile, extension: Option<&str>, meta: Option<&str>, icon: El, keeps: bool, c: &Colors) -> El {
    let ink = if meta.is_some() { c.text_muted } else { tone(extension.unwrap_or_default(), c) };
    let meta = meta.map_or_else(|| [extension.map(str::to_uppercase), Some(size(locale(), file.size))].into_iter().flatten().collect::<Vec<_>>().join(" · "), str::to_owned);
    let name = text(file.title.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * 1.25)).color(c.text).wrap_anywhere().max_lines(2);
    let body = col().grow(1.0).min_w(0.0).gap(2.0).child(name).child(digits(text(meta).font(sizes::SMALL).color(c.text_muted)).truncate());
    let tile = el().size(40.0, 40.0).center().radius(sizes::RADIUS_SM).fill(ink.alpha(0.16)).child(icons::sized(icon, sizes::ICON_LG).color(ink));
    let keep = keeps.then(|| icons::sized(icons::download(), sizes::ICON_MD).color(c.text_muted));
    let ground = row().key(key.to_owned()).w(288.0).max_w_full().padding(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.border);
    ground.child(tile).child(body).children(keep)
}
