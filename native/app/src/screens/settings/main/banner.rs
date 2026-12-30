use rune::{Cursor, Cx, El, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::Banner;
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::words::t;

use super::{Page, change};
use crate::Snowkite;
use crate::icons::tools::mod_mark;
use crate::kit::ring;
use crate::screens::decoration::banner::mod_shown;
use crate::theme::sizes;

const COLUMNS: f32 = 3.0;
const GAP: f32 = 12.0;
const HEIGHT: f32 = 40.0;
const MOD: &str = "mod:";

pub fn view(page: &Page, cx: &Cx<Snowkite>) -> El {
    let (theme, now) = (page.theme, page.now);
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.aquarium;
    let room = cx.layout_size("banners").map_or(page.room, |[width, _]| width);
    let width = ((room - GAP * (COLUMNS - 1.0)) / COLUMNS).floor();
    let chosen = AppPreferences::of(now).banner;
    let kinds = ["aquarium", "train", "kite"];
    let own = mod_shown(page.app).map(|of| of.id.as_str());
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
        let mark = mod_mark(of.catalog.as_ref().map(|origin| origin.id.as_str()), of.icon.as_str(), of.logo.as_deref(), sizes::ICON_MD, c.accent);
        option(format!("banner-mod-{}", of.id), format!("{MOD}{}", of.id), of.name.clone(), own == Some(&of.id), mark)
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
    let group = group.on_select_tx(choose).container(row().w_full().flex_wrap().gaps(GAP, GAP)).build();
    col().key("banners").w_full().child(group)
}
