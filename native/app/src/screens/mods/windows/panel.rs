//! The mods' dialog (`ModsDialog` of `src/command/ModsPanel.tsx`): the field that asks for a new one, and every mod to
//! open or close, set or delete.

use atrium_core::protocol::Mod;
use atrium_core::state::desk::View;
use atrium_core::state::workspace::mods::is_mod_shown;
use atrium_core::words::t;
use rune::tok::TextStyle;
use rune::{Color, Cursor, Cx, El, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;

use super::{listed, settings, surface};
use crate::kit::fields::Field;
use crate::kit::{Button, Dialog, Tone, icon_button, ring};
use crate::screens::menus::context_menu;
use crate::screens::rail::mod_items;
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// `MAX_MOD_REQUEST`, shared/mods.ts.
const MAX_REQUEST: usize = 2000;
/// the least a card takes across, and the room between two
const CARD: f32 = 208.0;
/// the width the cards share: the dialog, its edges aside
const ROOM: f32 = 736.0 - 2.0 * 20.0;

#[derive(Default)]
pub struct Panel {
    request: TextEdit,
    /// the mod whose deletion waits for a second press
    removing: Option<String>,
}

/// The dialogs changed: nothing half asked waits in one that closed.
pub(super) fn follow(app: &mut Atrium) {
    if !app.state.desk.ui().mods_open {
        app.mod_windows.panel.removing = None;
    }
}

pub(super) fn dialog(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let ui = app.state.desk.ui();
    if !ui.mods_open {
        return None;
    }
    let close = |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.open_mods_panel(false));
    let window = cx.window_size();
    let of = ui.mod_settings.as_deref().and_then(|id| listed(app, id));
    let Some(of) = of else {
        let width = (window.0 - 2.0 * sizes::GUTTER - 40.0).min(ROOM);
        return Some(Dialog::new("mods-panel", t().mods.heading).wide().child(list(app, width)).on_close(close).build(&app.look.theme, window));
    };
    // the dashboards show them in a drawer of their own
    if ui.view == View::Dashboards {
        return None;
    }
    let form = settings::form(app, &of.id, false, cx);
    Some(Dialog::new("mods-panel", &(t().mods.settings_view.title)(&of.name)).bare(736.0, None).child(form).on_close(close).build(&app.look.theme, window))
}

fn create(app: &mut Atrium, tx: &mut Tx) {
    let words = app.mod_windows.panel.request.text.trim().to_owned();
    // not sent, the reason is said and the words stay
    if !words.is_empty() && app.act(tx, |desk| desk.create_mod(&words, false)) {
        app.mod_windows.panel.request = TextEdit::default();
    }
}

fn list(app: &Atrium, width: f32) -> El {
    let (words, theme) = (&t().mods, &app.look.theme);
    let c = &theme.colors;
    let small = |said: &str| text(said.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap();
    let mut body = col().key("mods-list").w_full().gap(sizes::SPACE_3);
    if can(&app.state.store, "createMod", None) {
        let request = &app.mod_windows.panel.request;
        let mut field = Field::new("mods-request", words.new_heading, request).placeholder(words.new_placeholder).icon(icons::sparkles()).tall();
        field = field.on_edit(|app: &mut Atrium| &mut app.mod_windows.panel.request).on_submit(create);
        field = field.on_change(|app: &mut Atrium, _| settings::cut(&mut app.mod_windows.panel.request, MAX_REQUEST));
        if !request.text.trim().is_empty() {
            field = field.after(icon_button("mods-create", words.create, icons::send_up()).tone(Tone::Primary).small().on_press(create).build(theme));
        }
        let heading = text(words.new_heading).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text_muted);
        body = body.child(col().w_full().gap(sizes::SPACE_2).child(heading).child(field.build(theme)).child(small(words.new_hint)));
    } else {
        // a linked phone is told where mods are made, in place of the field that makes one
        body = body.child(text(words.from_computer).font(sizes::BODY).color(c.text_muted).wrap());
    }
    let mods = app.state.mods();
    if mods.is_empty() {
        return body;
    }
    let across = ((width + sizes::SPACE_2) / (CARD + sizes::SPACE_2)).floor().max(1.0);
    let wide = ((width + sizes::SPACE_2) / across - sizes::SPACE_2).floor();
    let cards = row().key("mods-grid").role("list").w_full().flex_wrap().gap(sizes::SPACE_2).items_stretch().children(mods.iter().map(|of| card(app, of, wide)));
    body.child(el().w_full().h(1.0).fill(c.border)).child(cards)
}

fn chip(said: &str, ink: Color, ground: Color) -> El {
    let said = text(said.to_owned()).font(sizes::SMALL).color(ink).truncate();
    row().h(sizes::COUNT).px(sizes::SPACE_2).items_center().radius(sizes::COUNT / 2.0).fill(ground).child(said)
}

fn card(app: &Atrium, of: &Mod, width: f32) -> El {
    let (words, theme, ui) = (&t().mods, &app.look.theme, app.state.desk.ui());
    let c = &theme.colors;
    let id = of.id.as_str();
    let open = is_mod_shown(&ui.open_mods, ui.mod_page.as_deref(), id);
    let chip = if of.draft {
        Some(chip(words.draft, c.text_muted, c.tint_2))
    } else if of.unread && !open {
        Some(chip(words.unread, c.permission, c.permission_soft))
    } else {
        open.then(|| chip(words.open, c.accent, c.accent_soft))
    };

    let (ink, ground) = if open { (c.accent_text, c.accent) } else { (c.accent, c.accent_soft) };
    let icon = icons::sized(icons::mod_icon(of.icon.as_str()), sizes::ICON_MD).color(ink);
    let icon = row().size(36.0, 36.0).center().radius(sizes::RADIUS_SM).fill(ground).child(icon);
    let mut said = col().grow(1.0).min_w(0.0).gap(2.0).child(text(of.name.clone()).font(sizes::STRONG).color(c.text).truncate());
    if !of.description.is_empty() {
        said = said.child(text(of.description.clone()).font(sizes::SMALL).color(c.text_muted).max_lines(2));
    }
    let face = row().w_full().grow(1.0).pt(sizes::SPACE_3).px(sizes::SPACE_3).pb(sizes::SPACE_2).gap(sizes::SPACE_3).items_start().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
    let face = ring(face.key(format!("mods-open-{id}")), theme).help(if open { words.close } else { words.open_title }).child(icon).child(said.a11y_hidden());
    let mut name = of.name.clone();
    if !of.description.is_empty() {
        name = format!("{name} {}", of.description);
    }
    let toggled = id.to_owned();
    let face = headless::Button::new(face).label(name).pressed(open).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        let width = surface(app).width;
        app.act(tx, |desk| {
            if !open {
                desk.open_mods_panel(false);
            }
            desk.toggle_mod(&toggled, width);
        });
    });

    let mut actions = row().gap(sizes::SPACE_1).items_center();
    if can(&app.state.store, "configureMod", None) {
        let id = id.to_owned();
        let set = icon_button(format!("mods-set-{id}"), words.settings, icons::settings()).help((words.settings_title)(&of.name)).small();
        actions = actions.child(set.on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.open_mod_settings(Some(&id)))).build(theme));
    }
    if can(&app.state.store, "deleteMod", None) {
        let gone = id.to_owned();
        actions = actions.child(if app.mod_windows.panel.removing.as_deref() == Some(id) {
            let confirm = Button::new(format!("mods-confirm-{id}"), words.confirm_remove).tone(Tone::Danger).small();
            confirm.on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.delete_mod(&gone))).build(theme)
        } else {
            let remove = icon_button(format!("mods-remove-{id}"), words.remove, icons::remove()).help((words.remove_title)(&of.name)).small();
            remove
                .on_press(move |app: &mut Atrium, tx: &mut Tx| {
                    app.mod_windows.panel.removing = Some(gone.clone());
                    // the button pressed is gone: the keyboard goes to the one that took its place
                    tx.focus_when_shown(format!("mods-confirm-{gone}"), false);
                })
                .build(theme)
        });
    }
    let foot = row().w_full().min_h(sizes::HEIGHT_LARGE).pl(sizes::SPACE_3).pr(sizes::SPACE_2).pb(sizes::SPACE_2).gap(sizes::SPACE_1).items_center();
    let foot = foot.children(chip).child(el().grow(1.0)).child(actions);
    let left = id.to_owned();
    let card = col().role("listitem").w(width).radius(sizes::RADIUS_MD).fill(c.glass_tint).border(1.0, if open { c.accent } else { c.tint_2 });
    let card = if open { card } else { card.hover_border(c.tint_3) };
    let card = card.child(face.build()).child(foot).on_hover_change(move |app: &mut Atrium, over: bool, _: &mut Tx| {
        if !over && app.mod_windows.panel.removing.as_deref() == Some(&*left) {
            app.mod_windows.panel.removing = None;
        }
    });
    let shown = id.to_owned();
    context_menu(format!("mods-card-{id}"), card, move |app| mod_items(app, &shown))
}

/// The ground of the choices of a form.
pub(super) fn sunken(theme: &Theme) -> Color {
    theme.colors.shade_2
}
