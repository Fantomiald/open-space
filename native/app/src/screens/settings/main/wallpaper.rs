//! The picture behind the panels, and how much of it they let through (`src/command/Wallpaper.tsx`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{El, FileDialogOptions, LineCap, Shape, SurfaceFit, Tx, canvas_with, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{Preferences, SavedWallpaper};
use snowkite_core::rules::wallpapers::{FIRST_OPACITY, MAX_WALLPAPER_BYTES, MAX_WALLPAPERS, WALLPAPERS, is_built_in_wallpaper, wallpaper_name, wallpaper_path};
use snowkite_core::words::t;

use super::Page;
use super::style::restyle;
use crate::kit::tiles::{self, Beside};
use crate::kit::{Create, Slider, Tile, Tone, digits, icon_button};
use crate::screens::shared::media::picture;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{sizes, wallpaper::is_picture};
use crate::{Snowkite, icons};

const HIGH: f32 = 66.0;
const LEAST: f32 = 104.0;

#[derive(Default)]
pub struct Adding {
    /// the name of the picture being sent, and the id the server gives it: none when it is not one
    coming: Option<(String, Receiver<Option<String>>)>,
    failed: bool,
    over: bool,
    /// where the slider was taken to, until the next frame
    opacity: Option<f32>,
}

pub fn chosen(now: &Preferences) -> &str {
    now.wallpaper.as_deref().unwrap_or_default()
}

fn choose(now: &mut Preferences, id: String) {
    if !id.is_empty() && now.panel_opacity.unwrap_or(100) == 100 {
        now.panel_opacity = Some(FIRST_OPACITY);
    }
    now.wallpaper = Some(id);
}

fn remove(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    restyle(app, tx, |now| {
        now.wallpapers.iter_mut().for_each(|own| own.retain(|each| each.id != id));
        if chosen(now) == id {
            now.wallpaper = Some(String::new());
        }
    });
}

fn read(path: &Path) -> Option<Vec<u8>> {
    std::fs::metadata(path).ok().filter(|about| about.is_file() && about.len() <= MAX_WALLPAPER_BYTES)?;
    std::fs::read(path).ok().filter(|bytes| is_picture(bytes.clone()))
}

fn add(app: &mut Snowkite, path: PathBuf) {
    let full = super::draft(app).and_then(|now| now.wallpapers.as_ref()).is_some_and(|own| own.len() >= MAX_WALLPAPERS);
    if full || app.settings.wallpaper.coming.is_some() {
        return;
    }
    let (tell, told) = channel();
    let (link, waker) = (app.link.clone(), app.waker.clone());
    let name = wallpaper_name(&path.file_name().unwrap_or_default().to_string_lossy());
    std::thread::spawn(move || {
        let id = read(&path).zip(link).and_then(|(bytes, link)| futures::executor::block_on(link.send_wallpaper(bytes)).ok()?.ok());
        let _ = tell.send(id);
        if let Some(wake) = waker {
            wake();
        }
    });
    app.settings.wallpaper.failed = false;
    app.settings.wallpaper.coming = Some((name, told));
}

pub fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(opacity) = app.settings.wallpaper.opacity.take() {
        restyle(app, tx, |now| now.panel_opacity = Some(opacity.round() as u64));
        changed = true;
    }
    let Some((name, told)) = &app.settings.wallpaper.coming else { return changed };
    let id = match told.try_recv() {
        Err(TryRecvError::Empty) => return changed,
        answer => answer.ok().flatten(),
    };
    let name = name.clone();
    app.settings.wallpaper.coming = None;
    app.settings.wallpaper.failed = id.is_none();
    if let Some(id) = id {
        restyle(app, tx, |now| {
            let own = now.wallpapers.get_or_insert_default();
            own.retain(|each| each.id != id);
            own.push(SavedWallpaper { id: id.clone(), name });
            choose(now, id);
        });
    }
    true
}

pub fn view(page: &Page, room: f32) -> El {
    let (app, theme, now) = (page.app, page.theme, page.now);
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.wallpaper;
    let size = (tiles::width(room, LEAST), HIGH);
    let own = now.wallpapers.as_deref().unwrap_or_default();
    let version = now.wallpaper_version.as_ref().map(|version| version.as_str()).unwrap_or_default();
    let on = chosen(now);

    let ink = c.tint_4;
    let slash = canvas_with(move |[wide, high], _| Shape::new().stroke_with([[0.0, 0.0], [wide, high]], false, 1.0, LineCap::Butt, ink)).w_full().h_full();
    let mut offered: Vec<(String, String, El)> = vec![(String::new(), words.none.to_owned(), slash)];
    let shipped = WALLPAPERS.iter().map(|id| ((*id).to_owned(), words.names.get(id).unwrap_or(id).to_owned()));
    let yours = own.iter().map(|each| (each.id.clone(), if each.name.is_empty() { words.yours.to_owned() } else { each.name.clone() }));
    for (id, name) in shipped.chain(yours) {
        let shown = picture(app, &wallpaper_path(&id, version, !theme.light, true), &name, SurfaceFit::Fill).unwrap_or_else(el);
        offered.push((id, name, shown.a11y_hidden()));
    }
    let at = offered.iter().position(|(id, ..)| id == on);
    let items = offered.into_iter().enumerate().map(|(place, (id, name, shown))| {
        let key = format!("wallpaper-{}", if id.is_empty() { "none" } else { &id });
        let beside = if own.iter().any(|each| each.id == id) { Beside::Icon } else { Beside::Nothing };
        Tile::new(key, name.clone(), size).on(at == Some(place)).beside(beside).picture([shown]).choice(id, name, theme)
    });
    let pick = |app: &mut Snowkite, _: usize, id: &str, tx: &mut Tx| {
        let id = id.to_owned();
        restyle(app, tx, |now| choose(now, id));
    };
    let group = headless::RadioGroup::new("wallpaper-choices").label(words.title).no_focus_follows().selected_opt(at).items(items);
    let group = group.on_select_tx(pick).container(tiles::container()).build();

    let state = &app.settings.wallpaper;
    let group = if state.over { group.box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 6.0, color: c.accent_soft, inset: false }) } else { group };
    let group = group.radius(sizes::RADIUS_MD).on_drop_hover(|app: &mut Snowkite, over, _: &mut Tx| app.settings.wallpaper.over = over).on_drop_files(
        |app: &mut Snowkite, paths, _: &mut Tx| {
            app.settings.wallpaper.over = false;
            if let Some(path) = paths.first() {
                add(app, path.to_path_buf());
            }
        },
    );
    let bins = own.iter().enumerate().filter(|(_, each)| !is_built_in_wallpaper(&each.id)).map(|(rank, each)| {
        let (id, name) = (each.id.clone(), if each.name.is_empty() { words.yours } else { &each.name });
        let bin = icon_button(format!("wallpaper-remove-{id}"), (words.remove)(name), icons::remove()).small().tone(Tone::Danger);
        let asks = &t().common.sure;
        let bin = sure::button(bin, Ask::new((asks.remove)(name), asks.remove_yes).said(asks.picture), move |app, tx| remove(app, &id, tx), theme);
        tiles::action(1 + WALLPAPERS.len() + rank, room, size, bin)
    });
    let group = col().w_full().child(group).children(bins.collect::<Vec<_>>());
    let failed = state.failed.then(|| text(words.unreadable).key("wallpaper-trouble").role("alert").font(sizes::SMALL).color(c.error).wrap().w_full());
    col().w_full().gap(12.0).child(group).children(failed)
}

/// What adds one of the user's, at the right of the title.
pub fn add_button(page: &Page) -> Option<El> {
    if page.now.wallpapers.as_ref().is_some_and(|own| own.len() >= MAX_WALLPAPERS) {
        return None;
    }
    let words = &t().settings.prefs.rows.wallpaper;
    let busy = page.app.settings.wallpaper.coming.is_some();
    let new = Create::new("wallpaper-add", if busy { words.sending } else { words.add }).disabled(busy).help(words.add_hint);
    let open = |_: &mut Snowkite, tx: &mut Tx| {
        tx.open_file(FileDialogOptions::default(), |app: &mut Snowkite, chosen, tx| match chosen {
            Ok(Some(path)) => add(app, path),
            Ok(None) => {}
            Err(error) => app.warn(&error.to_string(), tx),
        });
    };
    Some(new.on_press(open, page.theme).label(words.add_hint))
}

pub fn opacity(page: &Page) -> El {
    let words = &t().settings.prefs.rows.panel_opacity;
    let now = page.now.panel_opacity.unwrap_or(100);
    let said = (words.percent)(now as f64);
    let slider = Slider::new("panel-opacity", words.title, now as f32, 0.0..=100.0).step(1.0).said(said.clone()).wide();
    let slider = slider.on_change(|app: &mut Snowkite, value, _| app.settings.wallpaper.opacity = Some(value));
    let said = digits(text(said).font(sizes::SMALL)).color(page.theme.colors.text_secondary);
    let wide = if page.width <= super::look::PHONE { row().w_full() } else { row().w(240.0) };
    wide.gap(12.0).items_center().child(col().grow(1.0).min_w(0.0).child(slider.build(page.theme))).child(row().w(44.0).justify_end().child(said))
}
