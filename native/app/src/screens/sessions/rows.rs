//! The lines of the list, drawn: a section's title, a session or a pipeline run, what rests.

use std::collections::HashMap;

use atrium_core::help::format;
use atrium_core::protocol::{Machine, MachineState, Session};
use atrium_core::rules::list_sections::move_section;
use atrium_core::rules::session_names::display_name;
use atrium_core::state::list::labels::{self, state_label};
use atrium_core::state::list::list_groups::Need;
use atrium_core::state::list::queue::{attention_kind, is_working};
use atrium_core::state::list::status::session_status;
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, DragPayload, El, Mods, PayloadDragOutcome, PayloadHover, Shadow, TextStyle, Tx, col, el, row, text};

use rune_kit::headless;

use super::lines::{Kind, Line, sections};
use super::{Carried, agents_shown, face_of_run, file, fold, naming, open, open_run, part_key, send_sections, session};
use crate::Atrium;
use crate::icons;
use crate::kit::{digits, icon_button};
use crate::screens::branches;
use crate::screens::menus::context_menu;
use crate::screens::rail::saved_tags;
use crate::screens::sessions::naming::Named;
use crate::screens::shared::marks::{cache_dot, can_set, fit_tags, machine_badge, machine_offline, provider_chip, pull_request_mark, session_pin, session_title, status_pin};
use crate::theme::{Theme, sizes};

pub const AGENTS_SHOWN: usize = 3;
/// No tag of the list is wider (`shared/marks`).
const TAG_MOST: f32 = 128.0;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0);
const MINUTE: TextStyle = sizes::SMALL;
/// What is beside the tile of a session starts there.
const BESIDE: f32 = 54.0;

pub fn need_color(need: Need, theme: &Theme) -> Color {
    match need {
        Need::Ask => theme.colors.permission,
        Need::Error => theme.colors.error,
        Need::Finished => theme.colors.reply,
    }
}

/// How tall a line is, guessed until it is drawn.
pub fn guess(line: &Line) -> f32 {
    match line.kind {
        Kind::Title { .. } => 42.0,
        Kind::Row { .. } => 56.0,
        Kind::Empty => 30.0,
    }
}

fn edge(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// The parts of a line in sight that need to know how wide they are drawn: made with the view, the lines are not.
pub struct Fitted {
    title: Option<El>,
    tags: Option<El>,
    /// what the tags leave empty of the room they are given, taken by what follows them
    slack: f32,
    branch: Option<El>,
}

/// A title until it is fitted: the same elements.
fn plain_title(key: &str, name: &str, font: TextStyle, color: Color) -> El {
    row().key(format!("{key}-title")).w_fit().min_w(0.0).shrink_by(100.0).child(text(name.to_owned()).key(format!("{key}-title-words")).font(font).color(color).nowrap())
}

fn name_ink(idle: bool, lit: bool, theme: &Theme) -> Color {
    if idle && !lit { theme.colors.text_secondary } else { theme.colors.text }
}

fn active(app: &Atrium, id: &str) -> bool {
    // in tabs, a new session being asked for is what shows
    app.state.opened() == Some(id) && !(app.state.desk.ui().launcher_open && app.state.desk.tabbed())
}

fn shown(app: &Atrium, id: &str) -> bool {
    app.state.desk.shown().iter().any(|shown| shown == id)
}

/// The tags drawn on the second line of a session or of a run.
fn tags_of(app: &Atrium, session: &Session, run: Option<&str>) -> Vec<String> {
    match run {
        Some(run) => super::runs::run(app, run).and_then(|run| run.tags.clone()).unwrap_or_default(),
        None => session.tags.clone().unwrap_or_default(),
    }
}

fn fitted(app: &Atrium, key: &str, session: &Session, run: Option<&str>, resting: bool, cx: &mut Cx<Atrium>) -> Fitted {
    let theme = &app.look.theme;
    let lit = app.sessions.pointed.as_deref() == Some(key);
    let title = run.is_none().then(|| {
        let idle = resting || session_status(session, app.state.store.seen()).is_none();
        let font = if resting { sizes::BODY } else { NAME };
        session_title(&format!("{key}-title"), session, font, name_ink(idle, lit || active(app, &session.id), theme), lit, cx)
    });
    let tags = tags_of(app, session, run);
    let tags = (!resting && !tags.is_empty()).then(|| {
        let (hidden, cut) = app.sessions.fits.get(key).cloned().unwrap_or_default();
        let owner = key.to_owned();
        fit_tags(&format!("{key}-tags"), &tags, hidden.min(tags.len().saturating_sub(1)), &cut, saved_tags(app), theme, cx, move |app: &mut Atrium, hidden, cut, _| {
            app.sessions.fits.insert(owner.clone(), (hidden, cut));
        })
    });
    let slack = if tags.is_some() { slack(app, key, tags_of(app, session, run).len(), cx) } else { 0.0 };
    let branch = (!resting && run.is_none() && session.worktree.is_some()).then(|| branches::mark(app, &session.id, cx));
    Fitted { title, tags, slack, branch }
}

fn slack(app: &Atrium, key: &str, count: usize, cx: &Cx<Atrium>) -> f32 {
    let width = |name: &str| cx.layout_size(&format!("{key}-tags{name}")).map(|size| size[0]);
    let hidden = app.sessions.fits.get(key).map_or(0, |(hidden, _)| *hidden);
    let shown = count.saturating_sub(hidden);
    let chips = (0..shown).map(|at| width(&format!("-measure-{at}")).map(|width| width.min(TAG_MOST) + 4.0));
    let more = (hidden > 0).then(|| width("-measure-more").map(|width| width + 4.0));
    let used: Option<f32> = chips.chain(more).sum();
    width("").zip(used).map_or(0.0, |(room, used)| (room - used + 4.0).max(0.0))
}

/// For every line that may be built: Rune builds two views' worth on both sides of what is in sight. A line in the tree
/// keeps the same elements, an element that goes while the list glides trips Rune's painting.
pub fn fit(app: &Atrium, cx: &mut Cx<Atrium>) -> (HashMap<String, Fitted>, HashMap<String, Fitted>) {
    let list = &app.sessions;
    let around = |at: &std::ops::Range<usize>, count: usize| {
        let more = 2 * at.len() + 10;
        at.start.saturating_sub(more).min(count)..(at.end + more).min(count)
    };
    let mut lines = HashMap::new();
    for line in &list.lines[around(&list.seen, list.lines.len())] {
        if let Kind::Row { session: id, run, .. } = &line.kind
            && let Some(session) = session(app, id)
        {
            lines.insert(line.key.clone(), fitted(app, &line.key, session, run.as_deref(), false, cx));
        }
    }
    let mut resting = HashMap::new();
    for id in &list.resting[around(&list.seen_resting, list.resting.len())] {
        if let Some(session) = session(app, id) {
            resting.insert(id.clone(), fitted(app, id, session, None, true, cx));
        }
    }
    (lines, resting)
}

/// Where the arrows are: a ring, once they were used and while the list has the keyboard.
fn ringed(area: El, app: &Atrium, key: &str, part: usize, inset: f32) -> El {
    let list = &app.sessions;
    let here = list.keys && list.focused && list.part == part && list.cursor.as_deref() == Some(key);
    if here { area.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: app.look.theme.colors.focus, inset: inset > 0.0 }) } else { area }
}

/// Out of reach, without since when: the time of a zone takes a library the window does not have yet.
fn away(machine: &Machine) -> Option<String> {
    (machine.state == MachineState::Offline).then(String::new)
}

fn age(app: &Atrium, session: &Session) -> String {
    let since = if is_working(session) { session.busy_since.unwrap_or(session.state_since) } else { session.state_since };
    format::age(&labels::Words, (app.sessions.now - since).max(0.0) as i64)
}

fn time(app: &Atrium, words: String) -> El {
    digits(text(words).font(MINUTE)).color(app.look.theme.colors.text_muted)
}

fn pin(pinned: bool, theme: &Theme) -> Option<El> {
    let icon = icons::sized(icons::pin(), sizes::ICON_XS).color(theme.colors.text_muted);
    pinned.then(|| icon.role("img").label(t().session.list.pinned).help(t().session.list.pinned))
}

/// A line the pointer can carry to a section, once settings can be changed from here.
fn carried(line: El, app: &Atrium, key: &str, what: Carried) -> El {
    let line = if app.sessions.carried.as_ref() == Some(&what) { line.opacity(0.35) } else { line };
    if !can_set(&app.state.store, "listSections") {
        return line;
    }
    let start = what.clone();
    line.key(key.to_owned()).drag_payload(what).on_payload_drag_start(move |app: &mut Atrium, _, _: &mut Tx| app.sessions.carried = Some(start.clone())).on_payload_drag_end(
        |app: &mut Atrium, _: PayloadDragOutcome, _: &mut Tx| {
            app.sessions.carried = None;
            app.sessions.over = None;
        },
    )
}

/// Its group takes what is dropped on any of its lines.
fn target(line: El, app: &Atrium, on: &Line) -> El {
    let c = &app.look.theme.colors;
    let over = app.sessions.over.as_ref() == Some(&on.group);
    let line = match &app.sessions.carried {
        Some(Carried::Session(_)) if over => line.fill(c.accent_soft),
        Some(Carried::Section(_)) if over && matches!(on.kind, Kind::Title { .. }) => line.child(el().absolute(0.0, 0.0).w_full().h(2.0).fill(c.accent).inert()),
        _ => line,
    };
    let (takes, section) = (on.takes, on.section.clone());
    let group = on.group.clone();
    let accepted = section.clone();
    line.accepts_payload(move |_: &Atrium, payload: &DragPayload| match payload.downcast_ref::<Carried>() {
        Some(Carried::Session(_)) => takes,
        Some(Carried::Section(_)) => accepted.is_some(),
        None => false,
    })
    .on_payload_hover(move |app: &mut Atrium, hover: &PayloadHover, _: &mut Tx| {
        if hover.over() {
            app.sessions.over = Some(group.clone());
        } else if app.sessions.over.as_ref() == Some(&group) {
            app.sessions.over = None;
        }
    })
    .on_payload_drop(move |app: &mut Atrium, payload: &DragPayload, _, tx: &mut Tx| match payload.downcast_ref::<Carried>() {
        Some(Carried::Session(id)) => file(app, id, section.as_deref(), tx),
        Some(Carried::Section(id)) => {
            let current = sections(app);
            send_sections(app, &current, move_section(&current, id, section.as_deref()), tx);
        }
        None => {}
    })
}

pub fn line(app: &Atrium, at: usize, fitted: &HashMap<String, Fitted>) -> El {
    let list = &app.sessions;
    let Some(line) = list.lines.get(at) else { return el() };
    let last = list.lines.get(at + 1).is_none_or(|next| next.group != line.group);
    match &line.kind {
        Kind::Title { label, count, waiting, need, closed } => target(title(app, line, label, *count, need.map(|need| (need, *waiting)), *closed, at == 0), app, line),
        Kind::Empty => {
            let words = text(t().session.list.empty_section).font(sizes::SMALL).color(app.look.theme.colors.text_faint);
            target(col().w_full().pl(34.0).pr(16.0).py(4.0).child(words), app, line)
        }
        Kind::Row { session: id, run, pinned, .. } => {
            let Some(session) = session(app, id) else { return el() };
            let drawn = match run {
                Some(run) => run_row(app, line, run, session, *pinned, fitted.get(&line.key)),
                None => session_row(app, line, session, *pinned, fitted.get(&line.key)),
            };
            let (place, count) = list.places.get(&line.key).copied().unwrap_or((1, 1));
            let drawn = if drawn.0 { drawn.1.role("option").position_in_set(place, count) } else { drawn.1 };
            target(drawn.w_full().pb(if last { 0.0 } else { 1.0 }), app, line)
        }
    }
}

fn title(app: &Atrium, line: &Line, label: &str, count: usize, waits: Option<(Need, usize)>, closed: bool, first: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.list;
    let edits = can_set(&app.state.store, "listSections");
    let top = if first { 8.0 } else { 12.0 };
    if let Some(id) = &line.section
        && app.sessions.naming.of == Some(Named::Section(id.clone()))
    {
        return col().w_full().pt(top).pb(2.0).px(8.0).child(naming::section_field(app));
    }
    let chevron = if closed { icons::chevron_right() } else { icons::chevron_down() };
    let mut head = row().w_full().h(sizes::HEIGHT).pl(16.0).pr(44.0).gap(6.0).items_center().radius(sizes::RADIUS_SM);
    head = head
        .child(icons::sized(chevron, sizes::ICON_XS).color(c.text_muted))
        .child(text(label.to_owned()).font(sizes::LABEL).color(c.text_muted).truncate().shrink().min_w(0.0))
        .child(digits(text(count.to_string()).font(sizes::LABEL)).color(c.text_muted));
    let mut said = vec![label.to_owned(), count.to_string()];
    if let Some((need, waiting)) = waits.filter(|_| closed) {
        let color = need_color(need, theme);
        let number = digits(text(waiting.to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD))).color(color);
        let words = (words.waiting_count)(waiting as f64);
        head = head.child(row().min_w(18.0).h(18.0).px(4.0).center().radius(sizes::RADIUS_SM).fill(color.alpha(0.16)).help(words.clone()).child(number));
        said.push(words);
    }
    if app.sessions.menu_on.as_ref() == Some(&line.key) {
        head = head.fill(c.tint_1);
    }
    let head = ringed(head, app, &line.key, 0, 2.0);
    let mut area = row().w_full().items_center().hover_group().child(head);
    if let Some(id) = &line.section {
        let name = (words.new_in)(label);
        let on = app.sessions.keys && app.sessions.focused && app.sessions.part == 1 && app.sessions.cursor.as_ref() == Some(&line.key);
        let section = id.clone();
        let group = line.key.clone();
        let add = icon_button(part_key(&line.key, 1), name.clone(), icons::sized(icons::plus(), sizes::ICON_XS))
            .small()
            .on_press(move |app: &mut Atrium, tx: &mut Tx| super::new_session_in(app, &group, &section, tx))
            .build(theme)
            .focusable(false);
        let add = if on { ringed(add, app, &line.key, 1, 2.0) } else { add.group_opacity(0.0, 1.0) };
        area = area.child(row().pin(None, Some(2.0), Some(12.0), None).child(add));
    }
    let group = line.key.clone();
    let mut area = col().w_full().pt(top).pb(2.0).child(area);
    area = area
        .role("option")
        .label(said.join(", "))
        .expanded(!closed)
        .help(if edits && line.section.is_some() { words.section_title.to_owned() } else { (words.collapse)(label) })
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| {
            super::point_at(app, &group);
            fold(app, &group, tx);
        });
    let Some(id) = line.section.clone() else { return area };
    if edits {
        let named = id.clone();
        area = area.on_double_press(move |app: &mut Atrium, tx: &mut Tx| {
            app.act(tx, |desk| desk.name_section(Some(&named)));
        });
        area = carried(area, app, &line.key, Carried::Section(id.clone()));
    }
    let key = line.key.clone();
    context_menu(line.key.clone(), area, move |app| {
        app.sessions.menu_asked.replace(Some(key.clone()));
        super::section_menu(app, &id)
    })
}

/// The ground of a line: pointed at, open and with the keyboard, its menu open.
fn ground(area: El, app: &Atrium, key: &str, on: bool) -> El {
    let c = &app.look.theme.colors;
    if app.sessions.menu_on.as_deref() == Some(key) {
        area.fill(c.tint_2).box_shadow(edge(c.tint_4))
    } else if on {
        area.fill(c.tint_2).box_shadow(edge(c.tint_1))
    } else {
        area.fill(Color::TRANSPARENT).group_fill(c.tint_1)
    }
}

/// What every line of a session or of a run does: a press opens it, the pointer is known to be over it, its menu.
fn alive(area: El, key: &str, id: &str, press: impl Fn(&mut Atrium, bool, &mut Tx) + Clone + 'static) -> El {
    let (pressed, shifted) = (key.to_owned(), key.to_owned());
    let alone = press.clone();
    let (pointed, kept) = (key.to_owned(), id.to_owned());
    let area = area
        .on_double_press(move |app: &mut Atrium, tx: &mut Tx| super::keep_tab(app, &kept, tx))
        .cursor(Cursor::Pointer)
        .hover_group()
        .on_press(move |app: &mut Atrium, tx: &mut Tx| {
            super::point_at(app, &pressed);
            press(app, false, tx);
        })
        .on_press_with(Mods::SHIFT, move |app: &mut Atrium, tx: &mut Tx| {
            super::point_at(app, &shifted);
            alone(app, true, tx);
        })
        .on_hover_change(move |app: &mut Atrium, on, _| {
            if on {
                app.sessions.pointed = Some(pointed.clone());
            } else if app.sessions.pointed.as_ref() == Some(&pointed) {
                app.sessions.pointed = None;
            }
        });
    let (key, menu) = (key.to_owned(), id.to_owned());
    context_menu(key.clone(), area, move |app| {
        app.sessions.menu_asked.replace(Some(key.clone()));
        super::session_menu(app, &menu)
    })
}

struct Words {
    first: El,
    second: Option<El>,
}

/// The tile, then two lines at its right.
fn item(tile: El, words: Words, offline: Option<El>) -> El {
    let body = col().grow(1.0).min_w(0.0).gap(3.0).child(words.first).children(words.second).children(offline);
    row().w_full().min_h(50.0).px(8.0).py(7.0).gap(10.0).items_center().child(tile).child(body)
}

fn first_line(name: El, marks: impl IntoIterator<Item = El>, time: El, after: Option<El>) -> El {
    row().w_full().h(20.0).gap(6.0).items_center().child(name).child(el().grow(1.0).min_w(0.0)).children(marks).child(time).children(after)
}

/// Beside the tags, whose room is all of the line.
fn beside(part: El, fitted: Option<&Fitted>) -> El {
    match fitted.map(|fitted| fitted.slack) {
        Some(slack) if slack > 0.0 => part.transform_matrix([1.0, 0.0, 0.0, 1.0, -slack, 0.0]),
        _ => part,
    }
}

fn meta(parts: Vec<El>) -> Option<El> {
    (!parts.is_empty()).then(|| row().w_full().min_w(0.0).h(18.0).gap(6.0).items_center().clip_x().children(parts))
}

fn tags_drawn(key: &str, tags: &[String], fitted: Option<&Fitted>) -> Option<El> {
    if tags.is_empty() {
        return None;
    }
    let drawn = fitted.and_then(|fitted| fitted.tags.clone());
    Some(drawn.unwrap_or_else(|| col().key(format!("{key}-tags")).w_full().child(row().key(format!("{key}-tags-row")).h(sizes::HEIGHT_TAG))))
}

fn session_row(app: &Atrium, line: &Line, session: &Session, pinned: bool, fitted: Option<&Fitted>) -> (bool, El) {
    let (store, theme) = (&app.state.store, &app.look.theme);
    let (c, key) = (&theme.colors, line.key.as_str());
    if app.sessions.naming.of == Some(Named::Session(session.id.clone())) {
        return (false, col().px(8.0).child(naming::session_field(app)));
    }
    let seen = store.seen();
    let name = display_name(&session.name, session.title.as_deref());
    let state = state_label(session, attention_kind(session, seen));
    let words = &t().session.list;
    let since = age(app, session);
    let gone = session.machine.as_deref().and_then(|id| store.machine(id)).is_some_and(|machine| machine.listed.state == MachineState::Offline);
    let dim = |part: El| if gone { part.opacity(0.5) } else { part };
    let title = fitted.and_then(|fitted| fitted.title.clone());
    let title = title.unwrap_or_else(|| plain_title(key, name, NAME, c.text_secondary));
    let marks = provider_chip(&format!("{key}-provider"), session, store.preferences(), theme).into_iter().chain(pin(pinned, theme));
    let cache = cache_dot(&format!("{key}-cache"), session, app.sessions.now, store.preferences(), theme);
    let first = dim(first_line(title, marks, time(app, since.clone()), cache));

    let tags = tags_of(app, session, None);
    let mut second = vec![];
    second.extend(machine_badge(&format!("{key}-machine"), session, store, false, theme, away));
    second.extend(tags_drawn(key, &tags, fitted));
    if let Some(tag) = session.suggested_tag.as_ref().filter(|tag| tags.is_empty() && !tag.is_empty()) {
        let icon = icons::sized(icons::sparkles(), sizes::ICON_XS).color(c.compact);
        let words = text(tag.clone()).font(sizes::CAPTION).color(c.text_muted).nowrap();
        let chip = row().h(sizes::HEIGHT_TAG).px(6.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).border(1.0, c.tint_4).border_dash(3.0, 3.0);
        second.push(chip.help(t().session.detail.suggested_title).child(icon).child(words));
    }
    second.extend(fitted.and_then(|fitted| fitted.branch.clone()).map(|mark| beside(mark, fitted)));
    let links = session.pull_requests.as_deref().unwrap_or_default();
    second.extend(pull_request_mark(&format!("{key}-pr"), links, false, theme).map(|mark| beside(mark, fitted)));
    let agents = &session.subagents;
    if !agents_shown(app) && !agents.is_empty() {
        let count = digits(text(format!("+{}", agents.len())).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD))).color(c.text_muted);
        second.push(beside(count.help((words.subagents)(agents.len() as f64)), fitted));
    }
    let second = meta(second);
    let two = second.is_some();
    let tile = dim(session_pin(&format!("{key}-pin"), session, seen, false, Some(state), true, theme));
    let offline = machine_offline(&format!("{key}-offline"), session, store, theme, away);
    let item = item(tile, Words { first, second }, offline);

    let mut below = vec![];
    if let Some(answers) = answers(app, line, session, two) {
        below.push(answers);
    }
    if agents_shown(app) && !agents.is_empty() {
        let near = two || !below.is_empty();
        below.push(agents_drawn(app, line, session, near));
    }
    let card = ringed(ground(col().w_full().radius(sizes::RADIUS_MD).child(item).children(below), app, key, active(app, &session.id)), app, key, 0, 2.0);
    let id = session.id.clone();
    let area = alive(col().px(8.0).child(card), key, &session.id, move |app, alone, tx| super::pressed(app, &id, alone, tx));
    let area = if session.trigger.is_none() { carried(area, app, key, Carried::Session(session.id.clone())) } else { area };
    let other = if name == session.name { "" } else { &session.name };
    let label = [name, other, state].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
    let mut said = tags;
    said.extend(pinned.then(|| words.pinned.to_owned()));
    said.push(since);
    (true, area.label(label).description(said.join(", ")).checked(shown(app, &session.id)).focus_selected(false))
}

/// The one question a session asks, answered from its line.
fn answers(app: &Atrium, line: &Line, session: &Session, two: bool) -> Option<El> {
    let (prompt, question) = super::quick_question(session)?;
    let c = &app.look.theme.colors;
    let mut choices = row().key(format!("{}-answers", line.key)).w_full().gap(4.0).scroll_x();
    for (at, option) in question.options.iter().enumerate() {
        let (id, request, label) = (session.id.clone(), prompt.request_id.clone(), option.label.clone());
        let key = part_key(&line.key, at + 1);
        let name = text(option.label.clone()).font(sizes::LABEL).color(c.text_secondary).group_color(c.text).truncate().shrink().min_w(0.0);
        let button = row().key(key).w_fit().max_w(160.0).h(22.0).px(8.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_1).hover_fill(c.tint_2).hover_group();
        let button = button.box_shadow(edge(c.tint_2)).cursor(Cursor::Pointer).help(option.label.clone()).child(name);
        let press = move |app: &mut Atrium, tx: &mut Tx| super::answer(app, &id, &request, &label, tx);
        let button = headless::Button::new(button).label(option.label.clone()).on_press(press).build().focusable(false);
        choices = choices.child(ringed(button, app, &line.key, at + 1, 2.0));
    }
    Some(col().w_full().pl(BESIDE).pr(8.0).pb(8.0).mt(if two { -2.0 } else { -4.0 }).child(choices))
}

fn agents_drawn(app: &Atrium, line: &Line, session: &Session, near: bool) -> El {
    let c = &app.look.theme.colors;
    let words = &t().session.list;
    let agents = &session.subagents;
    let all = app.sessions.unfolded.contains(&session.id);
    let mut lines = col().key(format!("{}-agents", line.key)).w_full().pl(BESIDE).pr(8.0).pb(6.0).mt(if near { -2.0 } else { -8.0 });
    for agent in agents.iter().take(if all { agents.len() } else { AGENTS_SHOWN }) {
        let task = agent.task.as_deref().filter(|task| !task.is_empty() && *task != agent.name);
        let font = if task.is_some() { TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD) } else { sizes::LABEL };
        let name = text(agent.name.clone()).font(font).color(c.text_secondary).truncate();
        let name = if task.is_some() { name.shrink_by(0.0) } else { name.shrink().min_w(0.0) };
        let task = task.map(|task| text(task.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0));
        let dot = el().size(6.0, 6.0).radius(3.0).fill(c.working).mr(5.0);
        lines = lines.child(row().w_full().h(21.6).gap(6.0).items_center().child(dot).child(name).children(task));
    }
    if agents.len() > AGENTS_SHOWN {
        let part = super::quick_question(session).map_or(0, |(_, question)| question.options.len()) + 1;
        let said = if all { words.agents_less.to_owned() } else { (words.agents_more)((agents.len() - AGENTS_SHOWN) as f64) };
        let id = session.id.clone();
        let more = row().key(part_key(&line.key, part)).w_fit().h(21.6).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).role("button").label(said.clone());
        let more = more.expanded(all).hover_group().child(text(said).font(sizes::LABEL).color(c.text_muted).group_color(c.text));
        let more = more.on_press(move |app: &mut Atrium, _: &mut Tx| super::unfold(app, &id)).focusable(false);
        lines = lines.child(ringed(more, app, &line.key, part, 0.0));
    }
    lines
}

fn run_row(app: &Atrium, line: &Line, run: &str, front: &Session, pinned: bool, fitted: Option<&Fitted>) -> (bool, El) {
    let theme = &app.look.theme;
    let (c, key) = (&theme.colors, line.key.as_str());
    let face = face_of_run(app, run, front);
    let on = face.own.iter().any(|session| active(app, &session.id));
    let lit = on || app.sessions.pointed.as_deref() == Some(key);
    let name = text(face.name.clone()).font(NAME).color(name_ink(face.status.is_none(), lit, theme)).truncate().shrink().min_w(0.0);
    let since = age(app, front);
    let goes = !face.ready.is_empty();
    // the button that gives the go takes the place of the time
    let going = goes && (app.sessions.pointed.as_deref() == Some(key) || app.sessions.keys && app.sessions.focused && app.sessions.cursor.as_deref() == Some(key));
    let time = time(app, since.clone());
    let first = first_line(name, pin(pinned, theme), if going { time.opacity(0.0) } else { time }, None).help(face.last.clone());
    let mut second: Vec<El> = tags_drawn(key, &face.tags, fitted).into_iter().collect();
    second.extend(pull_request_mark(&format!("{key}-pr"), &face.pull_requests, false, theme).map(|mark| beside(mark, fitted)));
    let tile = status_pin(&format!("{key}-pin"), face.status, false, Some(&face.state), true, theme);
    let mut card = ground(row().w_full().items_center().radius(sizes::RADIUS_MD).child(item(tile, Words { first, second: meta(second) }, None)), app, key, on);
    if goes {
        let (run, ready) = (run.to_owned(), face.ready.clone());
        let go = icon_button(part_key(key, 1), face.go.clone(), icons::play().color(c.permission))
            .on_press(move |app: &mut Atrium, tx: &mut Tx| super::give_go(app, &run, &ready, tx))
            .build(theme)
            .focusable(false)
            .fill(c.panel_raised)
            .border(1.0, c.border);
        let go = ringed(go, app, key, 1, 2.0);
        card = card.child(row().pin(None, Some(0.0), Some(4.0), Some(0.0)).items_center().child(if going { go } else { go.opacity(0.0) }));
    }
    let card = ringed(card, app, key, 0, 2.0);
    let (id, target, known) = (run.to_owned(), face.target.clone(), face.known);
    let area =
        alive(col().px(8.0).child(card), key, &front.id, move |app, alone, tx| if known && !alone { open_run(app, &id, &target, tx) } else { open(app, &target, alone, tx) });
    let area = if front.trigger.is_none() { carried(area, app, key, Carried::Session(front.id.clone())) } else { area };
    let mut said = face.tags.clone();
    said.extend(pinned.then(|| t().session.list.pinned.to_owned()));
    said.extend([face.last.clone(), since]);
    let open = face.own.iter().any(|session| shown(app, &session.id));
    (true, area.label(format!("{}, {}", face.name, face.state)).description(said.join(", ")).checked(open).focus_selected(false))
}

/// What rests: one line, its name and since when.
pub fn resting(app: &Atrium, at: usize, fitted: &HashMap<String, Fitted>) -> El {
    let list = &app.sessions;
    let Some(session) = list.resting.get(at).and_then(|id| session(app, id)) else { return el() };
    let (store, theme) = (&app.state.store, &app.look.theme);
    let key = session.id.as_str();
    if list.naming.of == Some(Named::Session(session.id.clone())) {
        return col().w_full().px(8.0).pb(1.0).child(naming::session_field(app));
    }
    let name = display_name(&session.name, session.title.as_deref());
    let title = fitted.get(key).and_then(|fitted| fitted.title.clone());
    let title = title.unwrap_or_else(|| plain_title(key, name, sizes::BODY, theme.colors.text_secondary));
    let since = age(app, session);
    let badge = machine_badge(&format!("{key}-machine"), session, store, false, theme, away);
    let item = row().w_full().h(32.0).px(8.0).gap(10.0).items_center().radius(sizes::RADIUS_MD);
    let item = item.child(title).children(badge).child(el().grow(1.0).min_w(0.0)).child(time(app, since.clone()));
    let item = ringed(ground(item, app, key, active(app, key)), app, key, 0, 2.0);
    let id = session.id.clone();
    let area = alive(col().w_full().px(8.0).pb(1.0).child(item), key, key, move |app, alone, tx| open(app, &id, alone, tx));
    let label = format!("{name}, {}", t().composer.composer.resting);
    area.role("option").label(label).description(since).checked(shown(app, key)).focus_selected(false).position_in_set(at + 1, list.resting.len())
}
