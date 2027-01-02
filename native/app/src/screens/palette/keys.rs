//! The keyboard shortcuts (`src/command/Shortcuts.tsx`): a click on one listens for the keys to give it instead.

use std::collections::BTreeMap;

use rune::{Cursor, Cx, El, Key, KeyEvent, LiveRegion, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::rules::shortcuts::{KeyNames, ShortcutAction, ShortcutProblem, combo_keys, default_shortcuts, resolve_shortcuts, shortcut_problem, with_shortcut};
use snowkite_core::words::{SettingsPrefsShortcuts, t};

use crate::Snowkite;
use crate::icons;
use crate::keys::combo;
use crate::kit::shown::kbd;
use crate::kit::{Button, icon_button, ring};
use crate::screens::settings::main::{change, draft, look};
use crate::theme::sizes;

const MAC: bool = cfg!(target_os = "macos");
const OPTION: &str = if MAC { "⌥" } else { "Alt" };
const MODIFIER: &str = if MAC { "⌘" } else { "Ctrl" };
const SHIFT: &str = if MAC { "⇧" } else { "Shift" };

/// The user's own combos: as they are being changed in the settings, else as the server says.
fn own(app: &Snowkite) -> BTreeMap<String, String> {
    draft(app).or_else(|| app.state.store.preferences()).and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default()
}

fn shown(combo: &str) -> Vec<String> {
    combo_keys(combo, &KeyNames { r#mod: MODIFIER.to_owned(), alt: OPTION.to_owned(), shift: "⇧".to_owned(), mac: MAC })
}

fn in_one_piece(keys: &[String]) -> String {
    keys.join(if MAC { "" } else { "+" })
}

/// The keys the user gave an action (its default when they did not), in one piece.
pub fn keys_of(app: &Snowkite, action: ShortcutAction) -> String {
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    resolve_shortcuts(&own).get(action.as_str()).map(|combo| in_one_piece(&shown(combo))).unwrap_or_default()
}

fn label(action: ShortcutAction) -> &'static str {
    let words: &SettingsPrefsShortcuts = &t().settings.prefs.shortcuts;
    match action {
        ShortcutAction::Search => words.search,
        ShortcutAction::OpenFile => words.open_file,
        ShortcutAction::SearchFiles => words.search_files,
        ShortcutAction::Settings => words.settings,
        ShortcutAction::Usage => words.usage,
        ShortcutAction::Terminal => words.terminal,
        ShortcutAction::ThreadSearch => words.thread_search,
        ShortcutAction::NewSession => words.new_session,
        ShortcutAction::QuickSession => words.quick_session,
        ShortcutAction::TagSession => words.tag_session,
        ShortcutAction::NextWaiting => words.next_waiting,
        ShortcutAction::LastTab => words.last_tab,
        ShortcutAction::Dictate => words.dictate,
        ShortcutAction::WindowLeft => words.window_left,
        ShortcutAction::WindowRight => words.window_right,
        ShortcutAction::WindowZoom => words.window_zoom,
        ShortcutAction::NextSession => words.next_session,
        ShortcutAction::PreviousSession => words.previous_session,
        ShortcutAction::PreviousAsk => words.previous_ask,
        ShortcutAction::NextAsk => words.next_ask,
        ShortcutAction::FocusMessage => words.focus_message,
        ShortcutAction::RenameSession => words.rename_session,
        ShortcutAction::PinSession => words.pin_session,
        ShortcutAction::RestSession => words.rest_session,
        ShortcutAction::CloseSession => words.close_session,
        ShortcutAction::Changes => words.changes,
        ShortcutAction::Files => words.files,
        ShortcutAction::Browser => words.browser,
    }
}

fn save(app: &mut Snowkite, next: BTreeMap<String, String>, tx: &mut Tx) {
    change(app, tx, |preferences| preferences.shortcuts = Some(next));
}

/// While a row listens the next keys are for it alone: none reaches the window.
fn heard(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(action) = app.palette.listening else { return false };
    if event.key == Key::Escape {
        (app.palette.listening, app.palette.problem) = (None, None);
        return true;
    }
    let Some(combo) = combo(event, tx) else { return true };
    let (own, words) = (own(app), &t().settings.prefs.shortcuts);
    let current = resolve_shortcuts(&own);
    if let Some(problem) = shortcut_problem(&action, &combo, &current) {
        let why = match problem {
            ShortcutProblem::Reserved => words.reserved.to_owned(),
            ShortcutProblem::Taken(by) => (words.taken)(label(by)),
        };
        app.palette.problem = Some((action, why));
        return true;
    }
    (app.palette.listening, app.palette.problem) = (None, None);
    if current.get(action.as_str()) != Some(&combo) {
        save(app, with_shortcut(&own, &action, Some(&combo)), tx);
    }
    true
}

/// The groups of the section, in the order shown.
pub const GROUPS: [&str; 3] = ["shortcuts-everywhere", "shortcuts-sessions", "shortcuts-windows"];

pub fn group_name(id: &str) -> Option<&'static str> {
    let words = &t().settings.prefs.shortcuts.groups;
    [words.everywhere, words.sessions, words.windows].into_iter().zip(GROUPS).find(|(_, group)| *group == id).map(|(name, _)| name)
}

/// A row of the list: a shortcut the user can change, or one the window keeps as it is.
enum Row {
    Own(ShortcutAction),
    Kept(&'static str, Vec<&'static str>),
}

fn caps(app: &Snowkite, keys: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<El> {
    keys.into_iter().map(|key| kbd(key.as_ref(), false, &app.look.theme)).collect()
}

/// The keys of a shortcut, a button that listens for others.
fn combo_button(app: &Snowkite, action: ShortcutAction, combo: &str) -> El {
    let (theme, words) = (&app.look.theme, &t().settings.prefs.shortcuts);
    let c = &theme.colors;
    let key = format!("shortcut-{}", action.as_str());
    let on = app.palette.listening == Some(action);
    let keys = shown(combo);
    let mut body = row().key(key.clone()).min_h(28.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).help(words.change_hint);
    body = if on {
        body.px(8.0).fill(c.accent_soft).border(1.0, c.accent).child(text(words.listening).font(sizes::SMALL).color(c.text).a11y_hidden())
    } else {
        body.px(4.0).border(1.0, rune::Color::TRANSPARENT).hover_border(c.tint_4).children(caps(app, &keys).into_iter().map(El::a11y_hidden))
    };
    let listen = move |app: &mut Snowkite, tx: &mut Tx| {
        app.palette.problem = None;
        app.palette.listening = (app.palette.listening != Some(action)).then_some(action);
        tx.focus(key.clone(), false);
    };
    let button = headless::Button::new(ring(body.border_dash(3.0, 3.0), theme)).label((words.change)(label(action), &in_one_piece(&keys))).pressed(on).on_press(listen).build();
    button.on_key(heard).on_focus_change(move |app: &mut Snowkite, focused, _: &mut Tx| {
        if !focused && app.palette.listening == Some(action) {
            (app.palette.listening, app.palette.problem) = (None, None);
        }
    })
}

fn line(app: &Snowkite, item: Row, current: &BTreeMap<String, String>) -> El {
    let (theme, words) = (&app.look.theme, &t().settings.prefs.shortcuts);
    let c = &theme.colors;
    let mut right = row().flex_wrap().items_center().justify_end().gap(4.0);
    let name = match item {
        Row::Kept(name, keys) => {
            right = right.children(caps(app, keys));
            name
        }
        Row::Own(action) => {
            let combo = current.get(action.as_str()).map(String::as_str).unwrap_or_default();
            if let Some((_, why)) = app.palette.problem.as_ref().filter(|(refused, _)| *refused == action) {
                right = right.child(text(why.clone()).font(sizes::SMALL).color(c.permission));
            }
            right = right.child(combo_button(app, action, combo));
            if default_shortcuts().get(action.as_str()).is_some_and(|usual| usual != combo) {
                let reset = move |app: &mut Snowkite, tx: &mut Tx| save(app, with_shortcut(&own(app), &action, None), tx);
                right = right.child(icon_button(format!("shortcut-{}-reset", action.as_str()), (words.reset)(label(action)), icons::undo()).on_press(reset).build(theme));
            }
            // its cap is under those of the rows that do not change
            right = right.mr(-5.0);
            label(action)
        }
    };
    let name = text(name).font(sizes::BODY).color(c.text).wrap().grow(1.0).min_w(0.0);
    row().w_full().min_h(43.0).py(6.0).px(look::BLOCK_SIDE).gap(12.0).items_center().role("group").child(name).child(right)
}

/// The keyboard shortcuts, as the window listens to them: a section of the settings.
pub fn shortcuts(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().settings.prefs.shortcuts);
    let own = own(app);
    let current = resolve_shortcuts(&own);
    let groups = {
        use Row::{Kept, Own};
        use ShortcutAction::*;
        [
            vec![Own(Search), Own(OpenFile), Own(SearchFiles), Own(Settings), Own(Usage), Own(Terminal)],
            vec![
                Own(NewSession),
                Own(QuickSession),
                Own(TagSession),
                Own(NextWaiting),
                Own(NextSession),
                Own(PreviousSession),
                Own(LastTab),
                Own(FocusMessage),
                Own(Dictate),
                Own(PreviousAsk),
                Own(NextAsk),
                Kept(words.new_tab, vec![MODIFIER, "T"]),
                Kept(words.project_session, vec![OPTION, "1…9"]),
                Kept(words.command, vec!["/"]),
                Own(ThreadSearch),
                Kept(words.interrupt, vec!["esc"]),
                Kept(words.open_alone, vec![SHIFT, words.click]),
                Kept(words.open_beside, vec![MODIFIER, words.click]),
                Own(RenameSession),
                Own(PinSession),
                Own(RestSession),
                Own(CloseSession),
                Kept(words.close_current, vec![MODIFIER, "W"]),
                Kept(words.reopen_tab, vec![SHIFT, MODIFIER, "T"]),
                Kept(words.go_to_tab, vec![MODIFIER, "1…9"]),
                Kept(words.next_tab, vec![if MAC { "⌃" } else { "Ctrl" }, "tab"]),
                Kept(words.close_tab, if MAC { vec!["fn", "⌫"] } else { vec![words.delete_key] }),
            ],
            vec![
                Own(Changes),
                Own(Files),
                Own(Browser),
                Own(WindowLeft),
                Own(WindowRight),
                Own(WindowZoom),
                Kept(words.r#move, vec![OPTION, words.drag]),
                Kept(words.magnets, vec![MODIFIER]),
            ],
        ]
    };
    let said = match (app.palette.listening, &app.palette.problem) {
        (_, Some((_, why))) => why.clone(),
        (Some(action), None) => (words.listening_for)(label(action)),
        _ => String::new(),
    };
    let mut body = col().key("shortcuts").w_full().child(el().key("shortcuts-said").size(0.0, 0.0).role("status").label(said).live_region(LiveRegion::Polite));
    for (id, rows) in GROUPS.into_iter().zip(groups) {
        let rows = rows.into_iter().map(|item| line(app, item, &current));
        body = body.child(look::group(id, group_name(id), look::rows(rows, theme), theme));
    }
    if !own.is_empty() {
        let reset = |app: &mut Snowkite, tx: &mut Tx| {
            app.palette.problem = None;
            save(app, BTreeMap::new(), tx);
        };
        body = body.child(row().pt(16.0).child(Button::new("shortcuts-reset-all", words.reset_all).icon(icons::undo()).on_press(reset).build(theme)));
    }
    body
}

/// A key of the palette's foot, or one that is an icon.
pub fn cap(app: &Snowkite, icon: El) -> El {
    let c = &app.look.theme.colors;
    let icon = icons::sized(icon, sizes::ICON_XS).color(c.text_secondary);
    kbd("", false, &app.look.theme).child(icon)
}
