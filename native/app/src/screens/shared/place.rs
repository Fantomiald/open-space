//! What the pages of Snowkite share (the automations, the pipelines, the dashboards, the mods, the tools), as in
//! `src/command/Place.tsx`: a column with the name of the page, the field where what is wanted is described with a few
//! examples, and the panel that slides over the page from the right to make one of its things or to open it.

use rune::{Cursor, Cx, El, ScrollSpec, Shadow, TextEdit, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::words::t;

use crate::icons::tools::tool_mark;
use crate::kit::{frames, icon_button, sheet};
use crate::screens::tour;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// How wide the column of a page is, and what is over its name.
pub const COLUMN: f32 = 840.0;
const TOP: f32 = 44.0;
const BOTTOM: f32 = 64.0;
/// How wide the panel is at the most, and what it leaves of the page.
pub const PANEL: f32 = 600.0;
const LEFT: f32 = 48.0;
/// On each side of what the panel holds.
pub const PANEL_SIDE: f32 = 20.0;
const PANEL_HEAD: f32 = 52.0;
/// The rail and what is around a page: until the page was laid out once.
const AROUND: f32 = 72.0;
/// The name of what a panel is about.
const PANEL_TITLE: TextStyle = TextStyle::new(18.0, sizes::SEMIBOLD).lh(26.0).tracking(-0.27);

/// How wide a page is, its frame included.
#[derive(Clone, Copy)]
pub struct Room {
    pub width: f32,
}

/// `key`: that of the page.
pub fn room(key: &str, cx: &Cx<Snowkite>) -> Room {
    Room { width: cx.layout_size(key).map_or(cx.window_width() - AROUND, |[width, _]| width) }
}

impl Room {
    /// How wide the column of the page is.
    pub fn column(self) -> f32 {
        (self.width - 2.0 * self.side()).min(COLUMN)
    }

    fn side(self) -> f32 {
        if self.narrow() { 16.0 } else { 24.0 }
    }

    /// How many cards with a picture are side by side.
    pub fn cards(self) -> usize {
        if self.width <= 560.0 { 1 } else { 2 }
    }

    /// How many small tiles are side by side.
    pub fn tiles(self) -> usize {
        match self.width {
            width if width <= 432.0 => 1,
            width if width <= 760.0 => 2,
            _ => 3,
        }
    }

    pub fn narrow(self) -> bool {
        self.width <= 640.0
    }
}

/// What a page says of itself.
pub struct Said<'a> {
    /// `<key>` is its frame, `<key>-scroll` what scrolls in it, `<key>-panel` its panel
    pub key: &'a str,
    pub title: &'a str,
    pub note: &'a str,
    /// what is done there, at the right of its name
    pub action: Option<El>,
}

/// The page: its name, then what it holds, in a column in the middle; and its panel over it. Pressed beside the panel, the
/// page closes it.
pub fn page(app: &Snowkite, said: Said, panel: Option<El>, close: fn(&mut Snowkite, &mut Tx), content: El, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let Said { key, title, note, action } = said;
    let room = room(key, cx);
    let inside = col().w_full().max_w(COLUMN).pt(if room.narrow() { 20.0 } else { TOP }).pb(BOTTOM);
    let inside = inside.child(sheet::head_with(title, tour::button(app), Some(note), action, theme)).child(content);
    let scrolled = col().key(format!("{key}-scroll")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default());
    let main = scrolled.child(col().w_full().px(room.side()).items_center().child(inside));
    let frame = frames::page(app, key).key(key.to_owned()).role("region").label(title.to_owned()).child(main);
    slide(frame, key, PANEL, panel, close, theme, cx)
}

/// How wide the panel over a page that takes the window is.
pub fn panel_width(cx: &Cx<Snowkite>) -> f32 {
    (cx.window_width() - AROUND - LEFT).min(PANEL)
}

/// How wide the panel over a page of this width is.
pub fn slide_width(page: f32, most: f32) -> f32 {
    (page - LEFT).min(most)
}

/// `page` with its panel over it: square on its left, it slides in from the right.
pub fn slide(page: El, key: &str, most: f32, panel: Option<El>, close: fn(&mut Snowkite, &mut Tx), theme: &Theme, cx: &Cx<Snowkite>) -> El {
    if panel.is_none() {
        return page;
    }
    let veil = el().key(format!("{key}-veil")).absolute(0.0, 0.0).w_full().h_full().a11y_hidden().on_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, tx));
    slide_beside(page.child(veil), key, most, panel, theme, cx)
}

/// The same, what it leaves of the page still pressed.
pub fn slide_beside(page: El, key: &str, most: f32, panel: Option<El>, theme: &Theme, cx: &Cx<Snowkite>) -> El {
    let Some(panel) = panel else { return page };
    let c = &theme.colors;
    let width = slide_width(room(key, cx).width, most);
    let shade = Shadow { x: -16.0, y: 0.0, blur: 40.0, spread: 0.0, color: c.shade_3, inset: false };
    let card = row().key(format!("{key}-panel")).w(width).pin(None, Some(0.0), Some(0.0), Some(0.0)).fill(c.work).box_shadow(shade);
    // what is pressed in it, a button turned off too, never reaches the veil under it
    let card = card.child(el().absolute(0.0, 0.0).w_full().h_full().a11y_hidden().on_press(|_: &mut Snowkite, _: &mut Tx| {}));
    let card = card.child(el().w(1.0).h_full().fill(c.tint_3)).child(col().grow(1.0).min_w(0.0).h_full().min_h(0.0).instant_changes().child(panel));
    // the window lands its changes at once, and so does what the panel holds
    let card = card.animated_changes();
    let comes = Transition::asymmetric(Transition::offset(48.0, 0.0).combined(Transition::opacity()), Transition::offset(32.0, 0.0).combined(Transition::opacity()));
    let card = if cx.is_reduced_motion() { card.transition(Transition::identity()) } else { card.transition(comes).transition_motion(sizes::ease(0.21), sizes::ease(0.14)) };
    page.child(card)
}

/// The top of a panel: what closes it at the left, what is done at the right. Its cross is keyed `<key>-close`.
pub fn panel_head(key: &str, close: fn(&mut Snowkite, &mut Tx), ends: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let cross = icon_button(format!("{key}-close"), t().settings.close, icons::close()).on_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, tx)).build(theme);
    let bar = row().key(format!("{key}-head")).w_full().h(PANEL_HEAD).shrink_by(0.0).pl(PANEL_SIDE - 6.0).pr(12.0).gap(sizes::SPACE_2).items_center();
    bar.child(cross).child(el().grow(1.0)).children(ends)
}

/// What a panel is about: its mark, its name, a line under it.
pub fn panel_title(mark: Option<El>, name: &str, note: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = text(name.to_owned()).font(PANEL_TITLE).color(c.text).wrap().role("heading");
    let note = (!note.is_empty()).then(|| text(note.to_owned()).font(sizes::BODY).color(c.text_muted).wrap());
    row().w_full().px(PANEL_SIDE).pt(4.0).gap(12.0).items_center().children(mark).child(col().grow(1.0).min_w(0.0).gap(2.0).child(name).children(note))
}

/// What a panel holds, under its head: it scrolls.
pub fn panel_body(key: &str, inside: impl IntoIterator<Item = El>) -> El {
    let inside = col().w_full().px(PANEL_SIDE).pb(40.0).children(inside);
    col().key(format!("{key}-body")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(inside)
}

/// A part of a panel: what it is about, then what is set there.
pub fn panel_part(title: &str, action: Option<El>, inside: El, theme: &Theme) -> El {
    let title = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0)).color(theme.colors.text).truncate().role("heading");
    let head = row().w_full().min_h(sizes::HEIGHT_SMALL).gap(8.0).items_center().child(title).child(el().grow(1.0)).children(action);
    col().w_full().pt(20.0).gap(7.0).child(head).child(inside)
}

/// Something to ask for, under the field of a page: pressed, its words are in the field. `logo`: that of a tool.
pub struct Example {
    pub logo: Option<&'static str>,
    pub words: &'static str,
}

/// The examples under the field keyed `field`.
pub fn examples(field: &'static str, all: &[Example], edit: fn(&mut Snowkite) -> &mut TextEdit, theme: &Theme) -> El {
    let c = &theme.colors;
    let chips = all.iter().enumerate().map(|(at, one)| {
        let words = one.words;
        let mark = one.logo.map_or_else(|| icons::sized(icons::sparkles(), sizes::ICON_SM).color(c.text_muted), |logo| tool_mark(logo, sizes::ICON_SM, true, c.text));
        let chip = row().key(format!("{field}-example-{at}")).h(sizes::HEIGHT).px(10.0).gap(7.0).items_center().radius(sizes::RADIUS_MD).border(1.0, c.tint_2);
        let chip = chip.hover_border(c.tint_4).hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 0.0, c.focus).child(mark);
        let chip = chip.child(text(words).font(sizes::SMALL).color(c.text_muted).group_color(c.text).truncate().a11y_hidden());
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            edit(app).replace_text(words);
            tx.focus(field, false);
        };
        headless::Button::new(chip).label(words).on_press(press).build()
    });
    row().w_full().pt(9.0).gap(6.0).flex_wrap().children(chips)
}

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Runtime};
    use serde_json::json;
    use snowkite_core::net::link::{Outbox, news};
    use snowkite_core::state::desk::AddonsPage;

    use crate::{Snowkite, app};

    fn left(rt: &Runtime<Snowkite>) -> (f32, f32) {
        let panel = rt.elements().into_iter().find(|one| one.key.as_deref() == Some("addons-panel") && !one.exiting).expect("the panel is drawn");
        (panel.rect[0], panel.opacity)
    }

    #[test]
    fn a_panel_slides_in_from_the_right() {
        let (outbox, _up, _sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut rt = app(Snowkite::new(outbox, inbox, None, None)).headless_runtime((1440.0, 900.0), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let hello = json!({
            "t": "hello", "sessions": [], "preferences": { "language": "en", "reduceMotion": false, "toursSeen": ["tools"] }, "roots": ["/w"], "onboarded": true,
            "claude": { "found": true, "version": "2" }, "workerStatus": {}
        });
        rt.update(|app, tx| news(&hello.to_string()).for_each(|one| app.hear(one, tx)));
        rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Tools))));
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let ([x, y, w, h], _) = rt.presented("tools-add").expect("the button");
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.02);
        let (first, seen) = left(&rt);
        assert!(seen < 1.0, "it comes: {seen}");
        rt.frame(0.1);
        let (then, _) = left(&rt);
        rt.frame(0.3);
        let (last, seen) = left(&rt);
        assert!(first > then && then > last && seen >= 1.0, "{first} {then} {last} {seen}");
    }
}
