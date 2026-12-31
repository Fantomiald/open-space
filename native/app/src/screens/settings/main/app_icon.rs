use rune::{Cursor, El, SurfaceFit, Tx, el, row};
use rune_kit::headless;
use snowkite_core::protocol::AppIcon;
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::words::t;

use super::{Page, change};
use crate::Snowkite;
use crate::desktop::dock::{ICONS, picture};
use crate::icons::picture::bundled;
use crate::kit::ring;
use crate::theme::sizes;

const SIDE: f32 = 36.0;
/// The tile takes 824 of the 1024 points of its picture, as macOS asks.
const WHOLE: f32 = SIDE * 1024.0 / 824.0;
const CORNER: f32 = 9.0;
const OUT: f32 = 4.0;

pub fn view(page: &Page) -> El {
    let theme = page.theme;
    let words = &t().settings.prefs.rows.app_icon;
    let chosen = AppPreferences::of(page.now).app_icon;
    let items = ICONS.iter().map(|icon| {
        let id = icon.as_str();
        let around = (SIDE - WHOLE) / 2.0;
        let shown = el().absolute(around, around).size(WHOLE, WHOLE).children(bundled(id, picture(icon)).map(|pixels| el().w_full().h_full().pixels_fit(&pixels, SurfaceFit::Fit)));
        let edge = (*icon == chosen).then(|| {
            let side = SIDE + 2.0 * OUT;
            el().absolute(-OUT, -OUT).size(side, side).radius(CORNER + OUT).border(2.0, theme.colors.accent).inert()
        });
        let line = el().absolute(0.0, 0.0).size(SIDE, SIDE).radius(CORNER).border(sizes::BORDER, theme.colors.tint_3).inert();
        let tile = el().key(format!("app-icon-{id}")).size(SIDE, SIDE).radius(CORNER).cursor(Cursor::Pointer).child(shown.a11y_hidden()).child(line).children(edge);
        headless::RadioItem::new(id, words.options.get(id).unwrap_or(id)).visual(ring(tile, theme))
    });
    let choose = |app: &mut Snowkite, _: usize, id: &str, tx: &mut Tx| change(app, tx, |now| now.app_icon = Some(AppIcon::from(id)));
    let at = ICONS.iter().position(|icon| *icon == chosen);
    let group = headless::RadioGroup::new("app-icon-choices").label(words.title).no_focus_follows().selected_opt(at).items(items.collect::<Vec<_>>());
    group.on_select_tx(choose).container(row().flex_wrap().gap(14.0).px(OUT).py(OUT)).build()
}
