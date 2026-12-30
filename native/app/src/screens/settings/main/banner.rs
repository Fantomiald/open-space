use rune::{Cursor, Cx, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::elapsed;
use snowkite_core::protocol::Banner;
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::state::desk::Studio;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::workspace::making::Progress;
use snowkite_core::words::t;

use super::{Page, change, studio};
use crate::icons::fibre::fibre;
use crate::kit::{Button, ring};
use crate::screens::decoration::ground::picture_field;
use crate::screens::mods::windows::preview;
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const COLUMNS: f32 = 3.0;
const GAP: f32 = 12.0;
const HEIGHT: f32 = 40.0;
const MOD: &str = "mod:";

/// The light that runs round the tile of a banner being made, as in the page (`fibre.css`).
const LIGHT: [(f32, f32); 5] = [(0.0, 0.0), (0.72, 0.0), (0.80, 0.15), (0.88, 0.9), (0.92, 0.0)];

/// The page of a banner was clicked in its tile, which hears nothing under it.
pub fn pressed(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    if ui.settings_open && ui.studio.is_none() && app.state.mods().iter().any(|of| of.id == id && of.banner && !of.draft) {
        change(app, tx, |now| now.banner_mod = Some(id.to_owned()));
    }
}

pub fn view(page: &Page, cx: &mut Cx<Snowkite>) -> El {
    let (theme, now) = (page.theme, page.now);
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.aquarium;
    let room = cx.layout_size("banners").map_or(page.room, |[width, _]| width);
    let width = ((room - GAP * (COLUMNS - 1.0)) / COLUMNS).floor();
    let chosen = AppPreferences::of(now).banner;
    let kinds = ["aquarium", "train", "kite"];
    let own = now.banner_mod.as_deref().filter(|id| page.app.state.mods().iter().any(|of| of.id == **id && !of.draft));
    let mods: Vec<_> = page.app.state.mods().iter().filter(|each| own == Some(&each.id) || (each.banner && !each.draft)).collect();
    let option = |key: String, id: String, name: String, on: bool, picture: El| {
        let picture = row().w_full().h(HEIGHT).items_center().justify_center().clip_rounded(sizes::RADIUS_MD).child(picture);
        let frame = row().w_full().h(HEIGHT).radius(sizes::RADIUS_MD).child(picture);
        let frame = if on { frame.border(2.0, c.accent) } else { frame.border(1.0, c.border).hover_border(c.line) };
        let label = text(name.clone()).font(sizes::LABEL).color(if on { c.text } else { c.text_muted }).group_color(c.text).truncate().a11y_hidden();
        let body = col().key(key).w(width).gap(6.0).radius(sizes::RADIUS_MD).hover_group().cursor(Cursor::Pointer).child(frame).child(label);
        headless::RadioItem::new(id, name).visual(ring(body, theme))
    };
    let drawn = kinds.map(|id| {
        let name = words.options.get(id).unwrap_or(id).to_owned();
        option(format!("banner-{id}"), id.to_owned(), name, own.is_none() && id == chosen.as_str(), page.app.banner.thumb(&Banner::from(id)))
    });
    let made = mods.iter().map(|of| {
        let shown = el().w_full().h_full().padding(2.0).fill(c.nav).child(preview(page.app, &of.id, width, cx));
        option(format!("banner-mod-{}", of.id), format!("{MOD}{}", of.id), of.name.clone(), own == Some(&of.id), shown)
    });
    let items: Vec<_> = drawn.into_iter().chain(made).collect();
    let at = match own {
        Some(own) => mods.iter().position(|of| of.id == own).map(|at| kinds.len() + at),
        None => kinds.iter().position(|id| *id == chosen.as_str()),
    };
    let choose = |app: &mut Snowkite, _: usize, id: &str, tx: &mut Tx| {
        change(app, tx, |now| match id.strip_prefix(MOD) {
            Some(id) => now.banner_mod = Some(id.to_owned()),
            None => {
                now.banner = Some(Banner::from(id));
                now.banner_mod = now.banner_mod.take().map(|_| String::new());
            }
        });
    };
    let group = headless::RadioGroup::new("banner-choices").label(t().settings.prefs.groups.banner).no_focus_follows().selected_opt(at).items(items);
    let mut group = group.on_select_tx(choose).container(row().w_full().flex_wrap().gaps(GAP, GAP)).build();
    let studio = &t().settings.banner_studio;
    let at_time = studio::clock();
    let tile = |key: String, name: String, inside: Vec<El>, help: Option<String>, on: Studio| {
        let frame = el().w_full().h(HEIGHT).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).border(1.0, c.border).hover_border(c.line).children(inside);
        let label = crate::kit::digits(text(name.clone()).font(sizes::LABEL)).color(c.text_muted).group_color(c.text).truncate().a11y_hidden();
        let body = col().key(key).w(width).gap(6.0).radius(sizes::RADIUS_MD).hover_group().cursor(Cursor::Pointer).child(frame).child(label);
        let body = if let Some(help) = help { body.help(help) } else { body };
        let press = move |app: &mut Snowkite, tx: &mut Tx| studio::open(app, Some(on.clone()), tx);
        headless::Button::new(ring(body, theme)).label(name).on_press(press).build()
    };
    for (of, made) in studio::being_made(page.app, at_time) {
        let working = made.state == Progress::Working;
        let name = match made.state {
            Progress::Working => format!("{} {}", studio.making, elapsed(&Words, of.making.as_ref().map_or(0.0, |making| (at_time - making.at).max(0.0)) as i64)),
            Progress::Asking => studio.waiting.to_owned(),
            Progress::Stopped => t().addons.mods.unfinished.to_owned(),
        };
        let key = format!("banner-making-{}", of.id);
        let dots = picture_field(page.app, &key, 5, working, None, cx).map(|dots| el().absolute(0.0, 0.0).w_full().h_full().inert().child(dots));
        let light = working.then(|| fibre(&LIGHT.map(|(at, alpha)| (at, c.text.alpha(alpha))), 1.0, sizes::RADIUS_MD, 3.2));
        group = group.child(tile(key, name, dots.into_iter().chain(light).collect(), of.making.as_ref().map(|making| making.request.clone()), Studio::On(of.id.clone())));
    }
    if can(&page.app.state.store, "createMod", None) {
        let dots = picture_field(page.app, "banner-new-dots", 3, false, None, cx).map(|dots| el().absolute(0.0, 0.0).w_full().h_full().opacity(0.55).inert().child(dots));
        let plus = row().absolute(0.0, 0.0).w_full().h_full().center().child(icons::sized(icons::plus(), sizes::ICON_MD).color(c.text_secondary).group_color(c.text));
        group = group.child(tile("banner-new".to_owned(), studio.create.to_owned(), dots.into_iter().chain([plus]).collect(), None, Studio::Ask));
    }
    let edit = own.filter(|_| can(&page.app.state.store, "changeMod", None)).and_then(|id| mods.iter().find(|of| of.id == id)).map(|of| {
        let id = of.id.clone();
        let press = move |app: &mut Snowkite, tx: &mut Tx| studio::open(app, Some(Studio::On(id.clone())), tx);
        row().child(Button::new("banner-edit", (studio.edit)(&of.name)).small().icon(icons::pencil()).on_press(press).build(theme))
    });
    col().key("banners").w_full().gap(12.0).child(group).children(edit)
}
