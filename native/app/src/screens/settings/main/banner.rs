use rune::{Cx, El, Tx, col, el, row};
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
use crate::kit::tiles::{self, Beside};
use crate::kit::{Create, Tile, icon_button};
use crate::screens::decoration::ground::picture_field;
use crate::screens::mods::windows::preview;
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const COLUMNS: f32 = 3.0;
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

/// What makes one of the user's, at the right of the title.
pub fn new_button(page: &Page) -> Option<El> {
    let there = page.now.aquarium == Some(true) && can(&page.app.state.store, "createMod", None);
    there.then(|| Create::new("banner-new", t().settings.banner_studio.create).on_press(|app: &mut Snowkite, tx: &mut Tx| studio::open(app, Some(Studio::Ask), tx), page.theme))
}

pub fn view(page: &Page, cx: &mut Cx<Snowkite>) -> El {
    let (theme, now) = (page.theme, page.now);
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.aquarium;
    let room = cx.layout_size("banners").map_or(page.room, |[width, _]| width);
    let width = ((room - tiles::ACROSS * (COLUMNS - 1.0)) / COLUMNS).floor();
    let size = (width, HEIGHT);
    let chosen = AppPreferences::of(now).banner;
    let kinds = ["aquarium", "train", "kite"];
    let own = now.banner_mod.as_deref().filter(|id| page.app.state.mods().iter().any(|of| of.id == **id && !of.draft));
    let mods: Vec<_> = page.app.state.mods().iter().filter(|each| own == Some(&each.id) || (each.banner && !each.draft)).collect();
    let edits = can(&page.app.state.store, "changeMod", None);
    let option = |key: String, id: String, name: String, on: bool, beside: Beside, picture: El| {
        let picture = row().w_full().h_full().items_center().justify_center().child(picture);
        Tile::new(key, name.clone(), size).on(on).beside(beside).picture([picture]).choice(id, name, theme)
    };
    let drawn = kinds.map(|id| {
        let name = words.options.get(id).unwrap_or(id).to_owned();
        option(format!("banner-{id}"), id.to_owned(), name, own.is_none() && id == chosen.as_str(), Beside::Nothing, page.app.banner.thumb(&Banner::from(id)))
    });
    let made = mods.iter().map(|of| {
        let shown = el().w_full().h_full().fill(c.nav).child(preview(page.app, &of.id, width, cx));
        option(format!("banner-mod-{}", of.id), format!("{MOD}{}", of.id), of.name.clone(), own == Some(&of.id), if edits { Beside::Icon } else { Beside::Nothing }, shown)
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
    let mut group = group.on_select_tx(choose).container(tiles::container()).build();
    let studio = &t().settings.banner_studio;
    let at_time = studio::clock();
    let opens = |on: Studio| move |app: &mut Snowkite, tx: &mut Tx| studio::open(app, Some(on.clone()), tx);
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
        let tile = Tile::new(key, name, size).help(of.making.as_ref().map(|making| making.request.clone())).picture(dots.into_iter().chain(light));
        group = group.child(tile.button(theme).on_press(opens(Studio::On(of.id.clone()))).build());
    }
    let pencils = mods.iter().enumerate().filter(|_| edits).map(|(rank, of)| {
        let pencil = icon_button(format!("banner-edit-{}", of.id), (studio.edit)(&of.name), icons::pencil()).small().on_press(opens(Studio::On(of.id.clone())));
        tiles::action(kinds.len() + rank, room, size, pencil.build(theme))
    });
    col().key("banners").w_full().child(group).children(pencils.collect::<Vec<_>>())
}
