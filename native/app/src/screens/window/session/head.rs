//! The head of a session: its state and its name, its tags, what is quick to know of it, its agents and Git, then its other
//! tools, its menu and its cross.

use std::rc::Rc;

use rune::time::LocalTime;
use rune::{Cursor, Cx, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::Locale;
use snowkite_core::help::platform;
use snowkite_core::protocol::{Machine, MachineState, TimeFormat};
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::rules::shortcuts::{KeyNames, combo_keys, resolve_shortcuts};
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::layout::out::OutTarget;
use snowkite_core::state::list::labels::{locale, state_label};
use snowkite_core::state::list::queue::{attention_kind, is_paused, is_working};
use snowkite_core::words::t;

use super::{NAME_MAX, Shown, allowed, chips, leave, name_of, tools};
use crate::icons::fibre::fibre_line;
use crate::kit::buttons::icon_button;
use crate::kit::fields::Field;
use crate::screens::conversation::thread::Thread;
use crate::screens::menus::{Item, SessionActions, session_context_menu, session_menu_under};
use crate::screens::rail;
use crate::screens::shared::marks::{can, machine_badge, session_pin, session_title};
use crate::screens::swarm;
use crate::screens::window::tabs;
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

/// The name of a session in its head, smaller than a page's title.
const NAME: TextStyle = TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(21.0);
/// In a head this narrow the tags are not shown.
const NARROW: f32 = 512.0;
/// In tabs, what is said of the session has a line of its own up to this width, and its tags are not beside the tabs up to
/// the second one.
const TWO_LINES: f32 = 640.0;
const TABS_ALONE: f32 = 900.0;
const TAGS: f32 = 240.0;
/// In one narrower than this, Git is with the other tools once something else is beside the name: a head is one line.
const CROWDED: f32 = 400.0;

pub(super) fn head(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let c = &theme.colors;
    // drawn without its menus: those are over the whole window
    let mut layer = vec![];
    let line = chips::line(app, shown, cx, &mut layer);
    let in_tabs = tabs::in_window(app) && !shown.detached;
    let width = shown.window.width;
    let narrow = width <= NARROW;
    let one_line = in_tabs && width > TWO_LINES;

    let mut first = if one_line { row().shrink().min_w(0.0) } else { row().w_full() }
        .key("head-first")
        .h(sizes::HEIGHT)
        .gap(sizes::SPACE_2)
        .items_center()
        .children((!in_tabs).then(|| title(app, shown, cx)))
        .children(in_tabs.then(|| untrusted(shown, theme)).flatten());
    first = first.children(machine_badge(&format!("machine-{id}"), shown.session, &app.state.store, false, theme, |machine| {
        last_there(machine, cx.unix_ms(), app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()))
    }));
    let git = if git_is_a_tool(app, shown) { None } else { tools::git(app, id, narrow) };
    let agents = if shown.run.is_none() { tools::agents(app, shown, narrow, &mut layer) } else { None };
    let quick = agents.is_some() || git.is_some();
    let status = row().key("head-status").items_center().gap(if narrow { 0.0 } else { 2.0 }).children(agents).children(git);
    if one_line {
        // the tabs come first: the tags are beside them only where there is room for both. A session without one keeps the
        // button that gives it its first
        let untagged = shown.session.tags.as_ref().is_none_or(|tags| tags.is_empty());
        first = first.children((width > TABS_ALONE || untagged).then(|| row().shrink().min_w(0.0).max_w(TAGS).clip_x().child(rail::session_tags(app, id, cx))));
    } else if narrow && !in_tabs {
        // no room for the tags
        first = first.child(row().grow(1.0));
    } else {
        first = first.child(row().grow(1.0).min_w(0.0).clip_x().child(rail::session_tags(app, id, cx)));
    }
    let mut rows = col().w_full().px(sizes::SPACE_3 + 2.0);
    if in_tabs {
        let session = shown.session;
        let named = shown.window.rename.as_ref().map(|edit| row().grow(1.0).child(row().w(320.0).max_w_full().child(name_field(id, edit).build(theme))));
        let bar = row().w_full().h(tabs::HEIGHT).gap(sizes::SPACE_2).items_center().child(named.unwrap_or_else(|| tabs::bar(app, id, false, cx)));
        // the tab shown says its name to who sees it
        let heading = el().absolute(0.0, 0.0).size(1.0, 1.0).role("heading").label(display_name(&session.name, session.title.as_deref()));
        rows = rows.child(heading);
        if one_line {
            rows = rows.child(bar.child(first).children(line).child(status).child(controls(app, shown).key("head-controls")));
        } else {
            // what a session says of itself goes under the bar, only when it says something
            let tagged = session.tags.as_ref().is_some_and(|tags| !tags.is_empty()) || session.suggested_tag.is_some();
            let said = shown.several && quick || tagged || session.untrusted || session.machine.is_some() || line.is_some();
            let (beside, quick) = if shown.several { (None, Some(status)) } else { (Some(status), None) };
            // the tags too: in the bar while there is no line under it
            let tags = (!said).then(|| rail::session_tags(app, id, cx));
            rows = rows.child(bar.children(tags).children(beside).child(controls(app, shown).key("head-controls")));
            rows = rows.children(said.then(|| first.mt(4.0).children(line.map(|line| line.shrink())).children(quick)));
        }
    } else {
        rows = rows.child(first.children(line).child(status).child(controls(app, shown).key("head-controls")));
    }

    let mut head = col().w_full().hover_group().py(6.0).child(rows);
    if let Some(why) = &shown.session.error {
        let ink = c.error;
        let words = text(why.clone()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(ink).wrap().shrink().min_w(0.0);
        let icon = icons::sized(icons::failed(), sizes::ICON_SM).color(ink);
        head = head.child(
            row()
                .key(format!("error-{id}"))
                .role("alert")
                .label(why.clone())
                .mx(sizes::SPACE_3)
                .mt(6.0)
                .mb(2.0)
                .px(10.0)
                .py(6.0)
                .gap(sizes::SPACE_2)
                .items_center()
                .radius(sizes::RADIUS_SM)
                .fill(ink.alpha(0.08))
                .child(icon)
                .child(words),
        );
    }
    if is_working(shown.session) && !is_paused(shown.session) {
        head = head.children(fibre_line(c.working.mix(c.text, 0.3), cx.is_reduced_motion()));
    }
    if shown.detached {
        // alone in its window, its head is the title bar
        head = head.window_drag();
    } else if shown.several {
        let zoomed = id.to_owned();
        head = head.cursor(Cursor::Default).on_double_press(move |app: &mut Snowkite, tx: &mut Tx| zoom(app, &zoomed, tx));
    }
    let head = session_context_menu(format!("head-{id}"), head, id, actions(shown));
    col().w_full().child(head).child(el().w_full().h(1.0).fill(c.tint_2))
}

/// No room for Git in the head: it is in the list of the tools.
pub(super) fn git_is_a_tool(app: &Snowkite, shown: &Shown) -> bool {
    let in_tabs = tabs::in_window(app) && !shown.detached;
    let agents = !shown.agents.is_empty() && shown.run.is_none();
    !in_tabs && shown.window.width < CROWDED && (agents || chips::any(app, shown))
}

/// Since when a machine out of reach was last there, on the system's clock, with the day once that is not today: "" when
/// it never was, none while it is not offline.
pub fn last_there(machine: &Machine, now: i64, format: Option<&TimeFormat>) -> Option<String> {
    if machine.state != MachineState::Offline {
        return None;
    }
    let Some(seen_at) = machine.seen_at else { return Some(String::new()) };
    let (at, now) = (LocalTime::at(seen_at as i64), LocalTime::at(now));
    let twelve = format == Some(&TimeFormat::H12) || format != Some(&TimeFormat::H24) && locale() == Locale::En;
    let (hour, half) = if twelve { ((at.hour + 11) % 12 + 1, if at.hour < 12 { " AM" } else { " PM" }) } else { (at.hour, "") };
    let time = format!("{hour:02}:{:02}{half}", at.minute);
    if (at.year, at.month, at.day) == (now.year, now.month, now.day) {
        return Some(time);
    }
    let (first, second) = if locale() == Locale::Fr { (at.day, at.month) } else { (at.month, at.day) };
    Some(format!("{first:02}/{second:02} {time}"))
}

/// A machine in words, with since when it is out of reach (`last_there`): "On Studio, offline since 14:02".
pub fn machine_words(machine: &Machine, last_there: Option<String>) -> String {
    let words = &t().session.machine;
    let on = (words.on)(&machine.name);
    match last_there {
        Some(since) if since.is_empty() => format!("{on}, {}", words.offline),
        Some(since) => format!("{on}, {}", (words.offline_since)(&since)),
        None => on,
    }
}

/// Its state, then its name, which a double click writes over.
fn title(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> El {
    let (id, session, theme) = (shown.id, shown.session, &app.look.theme);
    let words = &t().session.detail;
    if let Some(edit) = &shown.window.rename {
        return row().w(196.0).child(name_field(id, edit).build(theme));
    }
    let c = &theme.colors;
    let seen = app.state.store.seen();
    let attention = attention_kind(session, seen);
    let label = state_label(session, attention);
    // without the keyboard its title steps back, unless it waits for the user
    let ink = if shown.several && !shown.active && attention.is_none() { c.text_muted } else { c.text };
    let (renamed, pointed) = (id.to_owned(), id.to_owned());
    let name = row()
        .key(format!("name-{id}"))
        .shrink()
        .min_w(0.0)
        .on_hover_change(move |app: &mut Snowkite, on, _| {
            if let Some(window) = app.session_window.window(&pointed) {
                window.pointed = on;
            }
        })
        .cursor(Cursor::Default)
        .on_double_press(move |app: &mut Snowkite, tx: &mut Tx| write_name(app, &renamed, tx))
        .child(session_title(&format!("title-{id}"), session, NAME, ink, shown.window.pointed, cx).help(words.rename_hint));
    let mut title = row()
        .role("heading")
        .label(display_name(&session.name, session.title.as_deref()))
        .items_center()
        .gap(sizes::SPACE_2)
        .shrink()
        .min_w(68.0)
        .child(session_pin(&format!("pin-{id}"), session, seen, false, Some(label), theme))
        .child(name);
    if shown.window.width > NARROW {
        title = title.max_w_frac(0.45);
    }
    title = title.children(untrusted(shown, theme));
    title
}

/// The session runs without the settings of its folder.
fn untrusted(shown: &Shown, theme: &Theme) -> Option<El> {
    let words = &t().session.detail;
    let shield = icons::sized(icons::shield_off(), sizes::ICON_SM).color(theme.colors.permission).opacity(0.85);
    let mark = row().key(format!("untrusted-{}", shown.id)).ml(2.0).role("img").label(words.untrusted).help(words.untrusted_title).child(shield);
    shown.session.untrusted.then_some(mark)
}

fn name_field(id: &str, edit: &TextEdit) -> Field {
    let [edited, sent, left, keys] = [(); 4].map(|()| id.to_owned());
    Field::new(format!("rename-{id}"), t().session.detail.new_name, edit)
        .on_edit(move |app: &mut Snowkite| {
            let me = &mut app.session_window;
            me.windows.get_mut(&edited).and_then(|window| window.rename.as_mut()).unwrap_or(&mut me.blank)
        })
        .on_submit(move |app: &mut Snowkite, tx: &mut Tx| send_name(app, &sent, tx))
        .on_blur(move |app: &mut Snowkite, _: &mut Tx| stop_writing(app, &left))
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, _: &mut Tx| {
            // during a composition, Escape is its own
            let composing = app.session_window.window(&keys).and_then(|window| window.rename.as_ref()).is_some_and(|edit| edit.preedit().is_some());
            let leaves = event.key == Key::Escape && !composing;
            if leaves {
                stop_writing(app, &keys);
            }
            leaves
        })
}

/// Its name in a field, to be written over.
pub fn write_name(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(name) = super::find(app, id).map(name_of) else { return };
    if let Some(window) = app.session_window.window(id) {
        window.rename = Some(TextEdit::new(name));
        tx.focus_when_shown(format!("rename-{id}"), false);
    }
}

fn stop_writing(app: &mut Snowkite, id: &str) {
    if let Some(window) = app.session_window.window(id) {
        window.rename = None;
    }
}

fn send_name(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(typed) = app.session_window.window(id).and_then(|window| window.rename.as_ref()).map(|edit| edit.text.clone()) else { return };
    let name = js::head(js::trim(&typed), NAME_MAX);
    let same = name.is_empty() || super::find(app, id).is_none_or(|session| name_of(session) == name);
    // not sent, and said: what was typed stays
    if same || super::rename(app, id, name, tx) {
        stop_writing(app, id);
    }
}

pub(super) fn zoom(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let zoomed = app.state.desk.ui().zoomed.as_deref() == Some(id);
    app.act(tx, |desk| desk.zoom((!zoomed).then_some(id)));
}

fn controls(app: &Snowkite, shown: &Shown) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let words = &t().session.detail;
    let controls = row().gap(sizes::SPACE_1);
    let tools = tools::list(app, id, git_is_a_tool(app, shown), &mut vec![]);
    let more = icon_button(format!("more-{id}"), words.more, icons::more()).build(theme);
    let closed = id.to_owned();
    let in_tabs = tabs::in_window(app) && !shown.detached;
    let hides = if in_tabs { t().focus.open_tabs.close_window } else { words.hide };
    let close = icon_button(format!("close-{id}"), if shown.detached { t().common.out.close } else { hides }, icons::close());
    let close = close.on_press(move |app: &mut Snowkite, tx: &mut Tx| if in_tabs { app.act(tx, |desk| desk.close_window(&closed)) } else { super::hide(app, &closed, tx) });
    let controls = controls.child(tools).child(session_menu_under(format!("more-{id}"), more, id, actions(shown)));
    if let Some(buttons) = swarm::panel_buttons(app, id).filter(|_| !shown.detached) {
        return controls.children(buttons);
    }
    // alone in tabs, a window has no cross: each tab has its own
    let crossed = shown.detached || shown.several || !app.state.desk.tabbed();
    controls.children(crossed.then(|| close.build(theme)))
}

/// What the head keeps out of sight, so it has room for its name: every action of the session, then the search, showing it
/// alone, taking it out and its keys.
fn actions(shown: &Shown) -> SessionActions {
    let (several, detached) = (shown.several, shown.detached);
    SessionActions {
        on_rename: Some(Rc::new(write_name)),
        on_leave: Some(Rc::new(leave::leave)),
        find: Some(Rc::new(|app, id| vec![search(app, id)])),
        keys: Some(Rc::new(|app, id| keys(app, id).into_iter().chain(allowed::item(app, id)).collect())),
        view: Some(Rc::new(move |app, id| view_rows(app, id, several, detached))),
        phone: false,
    }
}

fn search(app: &Snowkite, id: &str) -> Item {
    let words = &t().session.detail;
    let ui = app.state.desk.ui();
    let open = ui.search_open && app.state.desk.focused() == Some(id);
    let searched = id.to_owned();
    Item::new(if open { words.search_close } else { words.search }).key("search").icon(icons::search()).shortcut(search_keys(app)).on_select(move |app: &mut Snowkite, tx| {
        super::take_keyboard(app, &searched, tx);
        if open {
            app.act(tx, |desk| desk.open_search(false, ""));
        } else {
            // the bar is the conversation's, which it opens with its own shortcut
            super::show(app, &searched, PanelView::Thread, tx);
            <Thread as Place>::key(app, &KeyEvent { key: Key::Command('f'), mods: Mods::CMD }, tx);
        }
    })
}

/// The keys of the search, as the user set them.
pub fn search_keys(app: &Snowkite) -> String {
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let names = KeyNames { r#mod: platform::modifier(mac).into(), alt: platform::option(mac).into(), shift: platform::shift(mac).into(), mac };
    let keys = resolve_shortcuts(&own).get("threadSearch").map(|combo| combo_keys(combo, &names)).unwrap_or_default();
    keys.join(if mac { "" } else { "+" })
}

fn keys(app: &Snowkite, id: &str) -> Option<Item> {
    if !can(&app.state.store, "secrets", None) {
        return None;
    }
    let words = &t().session.detail;
    let held = super::find(app, id)?.secrets.as_ref().map_or(0, Vec::len);
    let session = id.to_owned();
    let mut item = Item::new(words.keys).key("keys").icon(icons::key()).help(words.keys_title);
    if held > 0 {
        item = item.badge(held.to_string());
    }
    Some(item.on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.open_secrets(Some(&session), ""))))
}

fn view_rows(app: &Snowkite, id: &str, several: bool, detached: bool) -> Vec<Item> {
    let words = &t().session.detail;
    let mut rows: Vec<Item> = crate::screens::branches::menu_item(app, id).into_iter().collect();
    if several {
        let zoomed = app.state.desk.ui().zoomed.as_deref() == Some(id);
        let session = id.to_owned();
        let item = if zoomed { Item::new(words.unzoom).icon(icons::minimize()).help(words.unzoom_title) } else { Item::new(words.zoom).icon(icons::maximize()) };
        rows.push(item.key("zoom").on_select(move |app: &mut Snowkite, tx| zoom(app, &session, tx)));
    }
    let target = OutTarget::Session { session_id: id.to_owned() };
    rows.push(if detached {
        Item::new(t().common.out.put_back).key("put-back").icon(icons::put_back()).on_select(move |app: &mut Snowkite, tx| {
            app.act(tx, |desk| desk.put_back(&target));
            tx.close_window();
        })
    } else {
        Item::new(t().common.out.pop_out).key("pop-out").icon(icons::pop_out()).on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.pop_out(&target)))
    });
    rows
}
