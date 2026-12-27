//! The list as a whole: its head, the lines in sight, what is hidden under its edge, what rests.

use std::borrow::Cow;

use rune::{Cursor, Cx, El, FocusGroupAxis, GrowthSpec, ScrollPos, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::{Value, json};
use snowkite_core::rules::shortcuts::{KeyNames, ShortcutAction, combo_keys, resolve_shortcuts};
use snowkite_core::state::layout::below::{Below, HiddenRow, below_of};
use snowkite_core::state::list::list_groups::{ListSort, Need};
use snowkite_core::words::t;

use super::card;
use super::lines::Kind;
use super::rows::{fit, guess, line, need_color, resting};
use super::{REST, WIDTH, keep, list_menu, new_session, options_menu, part_key, rest_shown, sort, toggle_rest, width};
use crate::Snowkite;
use crate::icons;
use crate::kit::frames::{ResizeHandle, empty};
use crate::kit::shown::skeleton_rows;
use crate::screens::menus::{context_menu, menu_under};
use crate::theme::sizes;

/// A line counts as hidden until this much of it shows.
const SHOWN: f32 = 20.0;
/// Narrower, the launcher is under the list and not at its right.
const WIDE: f32 = 960.0;
const REST_HEAD: f32 = 45.0;
const REST_LINE: f32 = 33.0;

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.list;
    let wide = cx.window_size().0 > WIDE;
    let (fitted, fitted_resting) = fit(app, cx);
    let list = &app.sessions;

    let mut scroller = col().key("list-scroller").w_full().grow(1.0).min_h(0.0);
    if !list.known {
        scroller = scroller.child(skeleton_rows("list-loading", words.loading, 5, Some(36.0), theme));
    } else if list.lines.is_empty() {
        scroller = scroller.child(empty(icons::sessions(), t().common.empty.sessions, Some(if wide { words.empty } else { words.empty_below }), theme));
    }
    let lines = col()
        .key("list-lines")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            list.lines.len(),
            56.0,
            |app: &Snowkite, at| Cow::Borrowed(app.sessions.lines.get(at).map_or("", |line| line.key.as_str())),
            move |app: &Snowkite, at| line(app, at, &fitted),
        )
        .virtual_row_estimates(|app: &Snowkite, at| app.sessions.lines.get(at).map(guess))
        .visible_rows_inset(0.0, SHOWN)
        .on_visible_rows_detail(|app: &mut Snowkite, rows| {
            let changed = app.sessions.seen != rows.overlapping;
            app.sessions.seen = rows.overlapping;
            changed
        });
    scroller = scroller.child(
        col()
            .key("list-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pb(12.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .on_scroll_offset_state(|app: &mut Snowkite, at: ScrollPos, tx: &mut Tx| {
                if std::mem::replace(&mut app.sessions.scrolled, at.offset[1]) != at.offset[1] {
                    card::scrolled(app, tx);
                }
            })
            .child(lines),
    );
    if let Some(below) = below(app) {
        scroller = scroller.child(below_pill(app, below));
    }

    let mut lists = col().key("list").w_full().grow(1.0).min_h(0.0).role("listbox").label(words.title).focusable(true).no_focus_ring();
    lists = lists.on_key(super::key).on_focus_change(|app: &mut Snowkite, focused, tx: &mut Tx| {
        app.sessions.focused = focused;
        if !focused {
            card::blurred(app, tx);
        }
    });
    if let Some(cursor) = &list.cursor {
        lists = lists.active_descendant(if list.part == 0 { cursor.clone() } else { part_key(cursor, list.part) });
    }
    lists = lists.child(scroller).children((!list.resting.is_empty()).then(|| rest(app, fitted_resting, cx)));

    // one stop of Tab, the list itself: above its first line the arrows go to the buttons of the head
    let mut nav = col().w_full().h_full().min_h(0.0).radius(sizes::RADIUS_LG).border(1.0, c.border).clip_rounded(sizes::RADIUS_LG);
    nav = nav.linear_gradient(std::f32::consts::PI, theme.nav_fill());
    nav = nav.role("navigation").label(words.title).focus_group().focus_group_axis(FocusGroupAxis::Vertical).focus_group_wrap(false).focus_group_active("list");
    nav = nav.child(head(app)).child(new_button(app, wide)).child(lists);
    let nav = context_menu("list-nav", nav, list_menu);

    let mut whole = el().w_full().h_full().child(nav);
    if wide {
        let now = width(app).or_else(|| cx.layout_size("list-nav").map(|size| size[0])).unwrap_or(268.0);
        let handle = ResizeHandle::new("list-resize", words.resize, now, WIDTH)
            .on_move(|app: &mut Snowkite, width, _| app.sessions.width = Some(width.round()))
            .on_end(|app: &mut Snowkite, tx: &mut Tx| {
                if let Some(width) = app.sessions.width.take() {
                    keep(app, "listWidth", json!(width), tx);
                }
            })
            .on_reset(|app: &mut Snowkite, tx: &mut Tx| {
                app.sessions.width = None;
                keep(app, "listWidth", Value::Null, tx);
            });
        whole = whole.child(row().pin(None, Some(0.0), Some(-5.0), Some(0.0)).child(handle.build(theme).focusable(false)));
    }
    whole
}

fn head(app: &Snowkite) -> El {
    let c = &app.look.theme.colors;
    let words = &t().session.list;
    let sorted = sort(app) != ListSort::State;
    let icon = icons::sized(icons::filter(), sizes::ICON_MD).color(if sorted { c.accent } else { c.text_muted });
    let button = row().size(32.0, 32.0).center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).hover_fill(c.tint_2).focus_ring(2.0, 0.0, c.focus).child(icon);
    let button = headless::Button::new(button.help(words.options)).label(words.options).build();
    let title = text(words.title).font(sizes::STRONG).color(c.text).role("heading");
    row().w_full().h(45.0).pl(16.0).pr(8.0).gap(2.0).items_center().child(title).child(el().grow(1.0)).child(menu_under("list-options", button, options_menu))
}

fn new_button(app: &Snowkite, wide: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let name = |here: &str, there: &str| if mac { here } else { there }.to_owned();
    let names = KeyNames { r#mod: name("⌘", "Ctrl"), alt: name("⌥", "Alt"), shift: "⇧".into(), mac };
    let keys = resolve_shortcuts(&own).get(ShortcutAction::NewSession.as_str()).map(|combo| combo_keys(combo, &names).join(if mac { "" } else { "+" }));
    // a sheet with a plus cut in it, in the colour of the main action
    let plus = el().size(20.0, 20.0).center().radius(sizes::RADIUS_SM).fill(c.accent).child(icons::sized(icons::plus(), sizes::ICON_XS).color(c.accent_text));
    let label = text(t().focus.new_session).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().shrink().min_w(0.0);
    let button = row().key("list-new").w_full().h(sizes::HEIGHT_LARGE).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).fill(c.tint_1).hover_fill(c.tint_2);
    let ring = |y: f32, spread: f32, color| Shadow { x: 0.0, y, blur: 0.0, spread, color, inset: true };
    let button = button.box_shadow(ring(0.0, 1.0, c.tint_2)).box_shadow(ring(1.0, 0.0, c.tint_1)).cursor(Cursor::Pointer).focus_ring(2.0, 0.0, c.focus);
    let key = |keys: String| {
        let keys = text(keys).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_muted);
        row().h(20.0).min_w(20.0).px(5.0).center().radius(sizes::RADIUS_SM).fill(c.tint_1).child(keys)
    };
    let button = button.child(plus).child(label).child(el().grow(1.0)).children(keys.filter(|keys| !keys.is_empty()).map(key));
    let button = headless::Button::new(button).label(t().focus.new_session).on_press(|app: &mut Snowkite, tx: &mut Tx| new_session(app, None, tx)).build();
    let (top, bottom) = if wide { (0.0, 10.0) } else { (8.0, 18.0) };
    col().w_full().px(8.0).pt(top).pb(bottom).child(button)
}

/// What the end of the list hides.
fn below(app: &Snowkite) -> Option<Below<Need>> {
    let list = &app.sessions;
    if list.seen.is_empty() {
        return None;
    }
    let hidden: Vec<HiddenRow<Need>> = list.lines[list.seen.end.min(list.lines.len())..].iter().filter_map(|line| hidden(&line.kind)).collect();
    below_of(&hidden)
}

fn hidden(kind: &Kind) -> Option<HiddenRow<Need>> {
    match kind {
        Kind::Row { need, .. } => Some(HiddenRow { need: *need, count: 1, row: true }),
        Kind::Title { need: Some(need), waiting, closed: true, .. } => Some(HiddenRow { need: Some(*need), count: *waiting, row: false }),
        _ => None,
    }
}

fn below_pill(app: &Snowkite, below: Below<Need>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.list;
    let count = below.count as f64;
    let said = match below.need {
        Some(Need::Finished) => (words.finished_below)(count),
        Some(_) => (words.waiting_below)(count),
        None => (words.more_below)(count),
    };
    let ink = below.need.map_or(c.text_secondary, |need| need_color(need, theme));
    let line = below.need.map_or(c.line, |need| need_color(need, theme).alpha(0.55));
    let pill = row().key("list-below").h(sizes::HEIGHT).pl(12.0).pr(10.0).gap(6.0).items_center().radius(sizes::HEIGHT / 2.0).fill(c.field).border(1.0, line).hover_group();
    let pill = pill.box_shadow(Shadow { x: 0.0, y: 6.0, blur: 18.0, spread: 0.0, color: c.shade_3, inset: false }).cursor(Cursor::Pointer);
    let lit = if below.need.is_some() { ink } else { c.text };
    let pill = pill.role("button").label(said.clone()).focusable(false).child(text(said).font(sizes::LABEL).color(ink).group_color(lit).nowrap());
    let pill = pill.child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(ink)).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        let list = &app.sessions;
        let mut lines = list.lines[list.seen.end.min(list.lines.len())..].iter().filter_map(|line| Some((line, hidden(&line.kind)?)));
        let wanted = lines.clone().find(|(_, hidden)| hidden.need == below.need).or_else(|| lines.next());
        if let Some((line, _)) = wanted {
            tx.scroll_center(line.key.clone());
        }
    });
    row().pin(Some(0.0), None, Some(0.0), Some(10.0)).justify_center().child(pill)
}

fn rest(app: &Snowkite, fitted: std::collections::HashMap<String, super::rows::Fitted>, cx: &Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let list = &app.sessions;
    let words = &t().focus;
    let (shown, count) = (rest_shown(app), list.resting.len());
    let chevron = if shown { icons::chevron_down() } else { icons::chevron_right() };
    let here = list.keys && list.focused && list.cursor.as_deref() == Some(REST);
    let mut head = row().key(REST).w_full().h(REST_HEAD - 1.0).px(16.0).gap(8.0).items_center().hover_group().cursor(Cursor::Pointer);
    head = head.role("button").label((words.resting)(count as f64)).expanded(shown).help(if shown { words.resting_hide } else { words.resting_show });
    head = head
        .child(icons::sized(icons::rest(), sizes::ICON_SM).color(c.text_muted).group_color(c.text))
        .child(text((words.resting)(count as f64)).font(sizes::LABEL).color(c.text_muted).group_color(c.text))
        .child(el().grow(1.0))
        .child(icons::sized(chevron, sizes::ICON_XS).color(c.text_muted).group_color(c.text))
        .on_press(|app: &mut Snowkite, tx: &mut Tx| {
            super::point_at(app, REST);
            toggle_rest(app, tx);
        });
    if here {
        head = head.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: c.focus, inset: true });
    }
    let mut section = col().key("list-rest-area").w_full().child(el().w_full().h(1.0).fill(c.panel_divider)).child(head);
    if shown {
        let lines = col()
            .key("list-resting")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                REST_LINE,
                |app: &Snowkite, at| Cow::Borrowed(app.sessions.resting.get(at).map_or("", String::as_str)),
                move |app: &Snowkite, at| resting(app, at, &fitted),
            )
            .on_visible_rows(|app: &mut Snowkite, rows| {
                let changed = app.sessions.seen_resting != rows;
                app.sessions.seen_resting = rows;
                changed
            });
        let most = cx.layout_size("list-nav").map_or(300.0, |size| size[1] * 0.45) - REST_HEAD;
        let tall = (count as f32 * REST_LINE + 7.0).min(most.max(REST_LINE));
        section = section.child(col().key("list-resting-body").w_full().h(tall).pb(8.0).scroll(ScrollSpec { stick_bottom: false }).child(lines));
    }
    section
}
