use rune::{Cursor, Cx, El, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::Banner;
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::words::t;

use super::{Page, change};
use crate::Snowkite;
use crate::kit::ring;
use crate::theme::sizes;

const COLUMNS: f32 = 3.0;
const GAP: f32 = 12.0;
const HEIGHT: f32 = 40.0;

pub fn view(page: &Page, cx: &Cx<Snowkite>) -> El {
    let (theme, now) = (page.theme, page.now);
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.aquarium;
    let room = cx.layout_size("banners").map_or(page.room, |[width, _]| width);
    let width = ((room - GAP * (COLUMNS - 1.0)) / COLUMNS).floor();
    let chosen = AppPreferences::of(now).banner;
    let kinds = ["aquarium", "train", "kite"];
    let items = kinds.map(|id| {
        let (on, name) = (id == chosen.as_str(), words.options.get(id).unwrap_or(id));
        let picture = page.app.banner.thumb(&Banner::from(id));
        let picture = row().w_full().h(HEIGHT).items_center().justify_center().clip_rounded(sizes::RADIUS_MD).child(picture);
        let frame = row().w_full().h(HEIGHT).radius(sizes::RADIUS_MD).child(picture);
        let frame = if on { frame.border(2.0, c.accent) } else { frame.border(1.0, c.border).hover_border(c.line) };
        let label = text(name.to_owned()).font(sizes::LABEL).color(if on { c.text } else { c.text_muted }).group_color(c.text).truncate().a11y_hidden();
        let body = col().key(format!("banner-{id}")).w(width).gap(6.0).radius(sizes::RADIUS_MD).hover_group().cursor(Cursor::Pointer).child(frame).child(label);
        headless::RadioItem::new(id, name).visual(ring(body, theme))
    });
    let choose = |app: &mut Snowkite, _: usize, id: &str, tx: &mut Tx| {
        change(app, tx, |now| now.banner = Some(Banner::from(id)));
    };
    let group = headless::RadioGroup::new("banner-choices")
        .label(t().settings.prefs.groups.banner)
        .no_focus_follows()
        .selected_opt(kinds.iter().position(|id| *id == chosen.as_str()))
        .items(items);
    let group = group.on_select_tx(choose).container(row().w_full().flex_wrap().gaps(GAP, GAP)).build();
    col().key("banners").w_full().child(group)
}
