//! The lines of the list, drawn: a section's title, a session or a pipeline run, what rests.

use std::collections::HashMap;

use rune::{Color, Cursor, Cx, DragPayload, El, Mods, PayloadDragOutcome, PayloadHover, Shadow, Span, TextStyle, Tx, col, el, rich, row, text};
use snowkite_core::help::format;
use snowkite_core::protocol::{Machine, MachineState, Session};
use snowkite_core::rules::list_sections::move_section;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::{self, state_label};
use snowkite_core::state::list::list_groups::Need;
use snowkite_core::state::list::queue::{attention_kind, is_working};
use snowkite_core::state::list::session_line::{LineTone, SessionLine, session_line};
use snowkite_core::state::list::status::{Status, session_status};
use snowkite_core::words::t;

use super::lines::{Kind, Line, hides, section_sorts, sections};
use super::menus::sort_label;
use super::{Carried, agents_shown, face_of_run, file, fold, naming, open, open_run, part_key, send_sections, session, sort};
use super::{answers, card};
use crate::Snowkite;
use crate::icons;
use crate::kit::shown::scrolling_name;
use crate::kit::{digits, dot, icon_button};
use crate::screens::branches;
use crate::screens::menus::context_menu;
use crate::screens::rail::saved_tags;
use crate::screens::sessions::naming::Named;
use crate::screens::shared::marks::{cache_dot, can_set, machine_mark, machine_offline, machine_text, pull_request_brief, session_title, status_tile, suggested_chip, tag_chips};
use crate::screens::window::session::last_there;
use crate::theme::{Theme, sizes};

pub const AGENTS_SHOWN: usize = 3;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0);
const MINUTE: TextStyle = sizes::SMALL;
const BESIDE: f32 = 8.0 + sizes::HEIGHT_LARGE + 10.0;
const SPAN: TextStyle = sizes::SMALL.lh(16.0);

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
        Kind::Row { .. } => 51.0,
        Kind::Empty => 30.0,
    }
}

fn edge(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// The words of a line in sight that slide when they are too long, which takes their width: made with the view, the
/// lines are not.
pub struct Fitted {
    title: Option<El>,
}

/// Long words until they are fitted: the same elements.
fn plain(key: String, words: &str, font: TextStyle, color: Color) -> El {
    let inner = format!("{key}-words");
    row().key(key).w_fit().min_w(0.0).shrink().child(text(words.to_owned()).key(inner).font(font).color(color).nowrap())
}

fn name_ink(idle: bool, lit: bool, gone: bool, theme: &Theme) -> Color {
    if gone {
        theme.colors.text_muted
    } else if idle && !lit {
        theme.colors.text_secondary
    } else {
        theme.colors.text
    }
}

fn active(app: &Snowkite, id: &str) -> bool {
    // in tabs, a new session being asked for is what shows
    app.state.opened() == Some(id) && !(app.state.desk.ui().launcher_open && app.state.desk.tabbed())
}

fn shown(app: &Snowkite, id: &str) -> bool {
    app.state.desk.shown().iter().any(|shown| shown == id)
}

/// Its machine is out of reach.
pub fn is_gone(app: &Snowkite, session: &Session) -> bool {
    session.machine.as_deref().and_then(|id| app.state.store.machine(id)).is_some_and(|machine| machine.listed.state == MachineState::Offline)
}

fn fitted(app: &Snowkite, key: &str, session: &Session, run: Option<&str>, resting: bool, cx: &mut Cx<Snowkite>) -> Fitted {
    let theme = &app.look.theme;
    let lit = app.sessions.pointed.as_deref() == Some(key);
    let gone = is_gone(app, session);
    let title = format!("{key}-title");
    let title = if let Some(run) = run {
        let face = face_of_run(app, run, session);
        let on = face.own.iter().any(|session| active(app, &session.id));
        let ink = name_ink(face.status.is_none(), lit || on, false, theme);
        scrolling_name(&title, &face.name, NAME, ink, lit, cx).w_fit().min_w(0.0).role("group").label(face.name)
    } else {
        let idle = resting || session_status(session, app.state.store.seen()).is_none();
        let ink = name_ink(idle, lit || active(app, &session.id), gone, theme);
        let title = session_title(&title, session, if resting { sizes::BODY } else { NAME }, ink, lit, cx);
        // beside its machine, which gives way first
        if resting { title } else { title.shrink_by(1.0) }
    };
    Fitted { title: Some(title) }
}

/// For every line that may be built: Rune builds two views' worth on both sides of what is in sight. A line in the tree
/// keeps the same elements, an element that goes while the list glides trips Rune's painting.
pub fn fit(app: &Snowkite, cx: &mut Cx<Snowkite>) -> (HashMap<String, Fitted>, HashMap<String, Fitted>) {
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
fn ringed(area: El, app: &Snowkite, key: &str, part: usize, inset: f32) -> El {
    let list = &app.sessions;
    let here = list.keys && list.focused && list.part == part && list.cursor.as_deref() == Some(key);
    if here { area.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: app.look.theme.colors.focus, inset: inset > 0.0 }) } else { area }
}

fn ringed_part(button: El, app: &Snowkite, key: &str, part: usize) -> El {
    ringed(button, app, key, part, 0.0)
}

/// Since when a machine is out of reach.
fn away(app: &Snowkite) -> impl Fn(&Machine) -> Option<String> {
    |machine| last_there(machine, app.sessions.now as i64, app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()))
}

fn age(app: &Snowkite, session: &Session) -> String {
    let since = if is_working(session) { session.busy_since.unwrap_or(session.state_since) } else { session.state_since };
    format::age(&labels::Words, (app.sessions.now - since).max(0.0) as i64)
}

/// Since when, in the colour of what waits for the user.
fn time(words: String, status: Option<Status>, theme: &Theme) -> El {
    let c = &theme.colors;
    let (font, ink) = match status {
        Some(Status::Permission | Status::Question) => (sizes::LABEL, c.permission),
        Some(Status::Error) => (sizes::LABEL, c.error),
        Some(Status::Finished) => (sizes::LABEL, c.reply),
        _ => (MINUTE, c.text_muted),
    };
    digits(text(words).font(font)).color(ink)
}

/// How long a session has been as it is.
pub fn since(app: &Snowkite, session: &Session) -> El {
    time(age(app, session), session_status(session, app.state.store.seen()), &app.look.theme)
}

fn pin(pinned: bool, theme: &Theme) -> Option<El> {
    let icon = icons::sized(icons::pin(), sizes::ICON_XS).color(theme.colors.text_muted);
    pinned.then(|| icon.role("img").label(t().session.list.pinned).help(t().session.list.pinned))
}

/// A line the pointer can carry to a section, once settings can be changed from here.
fn carried(line: El, app: &Snowkite, key: &str, what: Carried) -> El {
    let line = if app.sessions.carried.as_ref() == Some(&what) { line.opacity(0.35) } else { line };
    if !can_set(&app.state.store, "listSections") {
        return line;
    }
    let start = what.clone();
    line.key(key.to_owned()).drag_payload(what).on_payload_drag_start(move |app: &mut Snowkite, _, _: &mut Tx| app.sessions.carried = Some(start.clone())).on_payload_drag_end(
        |app: &mut Snowkite, _: PayloadDragOutcome, _: &mut Tx| {
            app.sessions.carried = None;
            app.sessions.over = None;
        },
    )
}

/// Its group takes what is dropped on any of its lines.
fn target(line: El, app: &Snowkite, on: &Line) -> El {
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
    line.accepts_payload(move |_: &Snowkite, payload: &DragPayload| match payload.downcast_ref::<Carried>() {
        Some(Carried::Session(_)) => takes,
        Some(Carried::Section(_)) => accepted.is_some(),
        None => false,
    })
    .on_payload_hover(move |app: &mut Snowkite, hover: &PayloadHover, _: &mut Tx| {
        if hover.over() {
            app.sessions.over = Some(group.clone());
        } else if app.sessions.over.as_ref() == Some(&group) {
            app.sessions.over = None;
        }
    })
    .on_payload_drop(move |app: &mut Snowkite, payload: &DragPayload, _, tx: &mut Tx| match payload.downcast_ref::<Carried>() {
        Some(Carried::Session(id)) => file(app, id, section.as_deref(), tx),
        Some(Carried::Section(id)) => {
            let current = sections(app);
            send_sections(app, &current, move_section(&current, id, section.as_deref()), tx);
        }
        None => {}
    })
}

pub fn line(app: &Snowkite, at: usize, fitted: &HashMap<String, Fitted>) -> El {
    let list = &app.sessions;
    let Some(line) = list.lines.get(at) else { return el() };
    let last = list.lines.get(at + 1).is_none_or(|next| next.group != line.group);
    match &line.kind {
        Kind::Title { label, count, waiting, need, closed } => target(title(app, line, label, *count, need.map(|need| (need, *waiting)), *closed, at == 0), app, line),
        Kind::Empty => {
            let words = text(t().session.list.empty_section).font(sizes::SMALL).color(app.look.theme.colors.text_faint);
            target(col().w_full().pl(16.0).pr(16.0).py(4.0).child(words), app, line)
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

fn title(app: &Snowkite, line: &Line, label: &str, count: usize, waits: Option<(Need, usize)>, closed: bool, first: bool) -> El {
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
    let own_sort = line.section.as_ref().and_then(|id| section_sorts(app).get(id).copied()).filter(|own| *own != sort(app));
    if let Some(own) = own_sort {
        let words = (words.sorted_by)(sort_label(own));
        let icon = icons::sized(icons::sort(), sizes::ICON_XS).color(c.text_muted);
        head = head.child(row().key(format!("{}-sorted", line.key)).center().help(words.clone()).child(icon));
        said.push(words);
    }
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
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| super::new_session_in(app, &group, &section, tx))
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
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            super::point_at(app, &group);
            fold(app, &group, tx);
        });
    let Some(id) = line.section.clone() else { return area };
    if edits {
        let named = id.clone();
        area = area.on_double_press(move |app: &mut Snowkite, tx: &mut Tx| {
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
fn ground(area: El, app: &Snowkite, key: &str, on: bool) -> El {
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
fn alive(area: El, key: &str, id: &str, press: impl Fn(&mut Snowkite, bool, &mut Tx) + Clone + 'static) -> El {
    let (pressed, shifted) = (key.to_owned(), key.to_owned());
    let alone = press.clone();
    let (pointed, kept) = (key.to_owned(), id.to_owned());
    let area = area
        .on_double_press(move |app: &mut Snowkite, tx: &mut Tx| super::keep_tab(app, &kept, tx))
        .cursor(Cursor::Pointer)
        .hover_group()
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            super::point_at(app, &pressed);
            press(app, false, tx);
        })
        .on_press_with(Mods::SHIFT, move |app: &mut Snowkite, tx: &mut Tx| {
            super::point_at(app, &shifted);
            alone(app, true, tx);
        })
        .on_hover_change(move |app: &mut Snowkite, on, tx: &mut Tx| {
            if on {
                app.sessions.pointed = Some(pointed.clone());
                return;
            }
            card::left(app, &pointed, tx);
            if app.sessions.pointed.as_ref() == Some(&pointed) {
                app.sessions.pointed = None;
            }
        });
    let (key, menu) = (key.to_owned(), id.to_owned());
    context_menu(key.clone(), area, move |app| {
        app.sessions.menu_asked.replace(Some(key.clone()));
        super::session_menu(app, &menu)
    })
}

/// Its state, then its lines at its right: what it asks, or its agents, go on below its state.
fn item(mark: El, goes_on: bool, lines: impl IntoIterator<Item = El>) -> El {
    let body = col().grow(1.0).min_w(0.0).gap(4.0).children(lines);
    let item = row().w_full().min_h(50.0).px(8.0).py(4.0).gap(10.0).child(mark).child(body);
    if goes_on { item.items_start() } else { item.items_center() }
}

fn first_line(name: El, marks: impl IntoIterator<Item = El>, time: Option<El>, after: Option<El>) -> El {
    let end = marks.into_iter().chain(time).chain(after).map(|each| each.ml(10.0));
    row().w_full().h(20.0).items_center().clip_x().child(name).child(el().grow(1.0).min_w(0.0)).children(end)
}

/// The tags of a session under its name.
fn tags_line(key: &str, tags: &[String], suggested: Option<&str>, app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let chips = match suggested.filter(|_| tags.is_empty()) {
        Some(tag) => suggested_chip(&format!("{key}-suggested"), tag, theme),
        None => tag_chips(&format!("{key}-tags"), tags, true, saved_tags(app), theme),
    };
    let chips = row().grow(1.0).min_w(0.0).clip_x().child(chips.min_w(0.0));
    row().key(format!("{key}-second")).w_full().h(18.0).items_center().child(chips)
}

/// What comes before the words of a line: who asks in a pipeline, and what for.
fn leads(line: &SessionLine, who: Option<&str>) -> (Option<String>, Option<String>) {
    let mut lead = line.lead.clone();
    if who.is_some() {
        lead = lead.map(|lead| {
            let mut letters = lead.chars();
            letters.next().into_iter().flat_map(char::to_lowercase).chain(letters).collect()
        });
    }
    (who.map(|who| format!("{who}:")), lead)
}

/// The line under a title: what the session asks. `whole`: it can be answered under it, so all of it is there to read.
fn asks(key: &str, line: &SessionLine, who: Option<&str>, whole: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let (who, lead) = leads(line, who);
    let (mut words, mut spans) = (String::new(), vec![]);
    if let Some(who) = who {
        spans.push(Span::new(0, who.len()).color(c.text_secondary));
        words = format!("{who} ");
    }
    words.extend(lead.map(|lead| format!("{lead} ")));
    let from = words.len();
    words.push_str(&line.text);
    if line.code {
        spans.push(Span::new(from, words.len()).mono().size(sizes::TEXT_2XS).color(c.text_secondary));
    }
    let said = rich(words, spans).key(format!("{key}-asks-text")).font(SPAN).color(c.permission).shrink().min_w(0.0);
    let said = if whole { said.wrap_anywhere() } else { said.truncate() };
    let more = line.more.map(|more| text(format!("+{more}")).key(format!("{key}-asks-more")).font(SPAN).color(c.text_muted).nowrap());
    row().key(format!("{key}-asks")).w_full().gap(5.0).child(said).children(more)
}

/// The same line for who hears the list.
fn heard(line: &SessionLine, who: Option<&str>) -> String {
    let (who, lead) = leads(line, who);
    [who, lead, Some(line.text.clone()), line.more.map(|more| format!("+{more}"))].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

fn session_row(app: &Snowkite, line: &Line, session: &Session, pinned: bool, fitted: Option<&Fitted>) -> (bool, El) {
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
    let gone = is_gone(app, session);
    let title = fitted.and_then(|fitted| fitted.title.clone());
    let title = title.unwrap_or_else(|| plain(format!("{key}-title"), name, NAME, c.text_secondary));
    let mut marks: Vec<El> = pin(pinned, theme).into_iter().collect();
    marks.extend(machine_mark(&format!("{key}-machine"), session, store, theme, away(app)).filter(|_| !gone));
    let agents = &session.subagents;
    let links = session.pull_requests.as_deref().unwrap_or_default();
    if !agents_shown(app) && !agents.is_empty() {
        let count = digits(text(agents.len().to_string()).font(MINUTE)).color(c.text_muted);
        let said = (words.subagents)(agents.len() as f64);
        let icon = icons::sized(icons::agent(), sizes::ICON_XS).color(c.text_muted);
        marks.push(row().key(format!("{key}-agents-count")).shrink_by(0.0).gap(4.0).items_center().role("img").label(said.clone()).help(said).child(icon).child(count));
    }
    if session.worktree.is_some() && links.is_empty() {
        marks.push(branches::mark(app, &session.id));
    }
    marks.extend(pull_request_brief(&format!("{key}-pr"), links, theme).filter(|_| !hides(app, "pulls")));
    let tags = session.tags.as_deref().filter(|_| !hides(app, "tags")).unwrap_or_default();
    let suggested = session.suggested_tag.as_deref().filter(|tag| tags.is_empty() && !tag.is_empty() && !hides(app, "tags"));
    let cache = cache_dot(&format!("{key}-cache"), session, app.sessions.now, store.preferences(), theme);
    let status = session_status(session, seen);
    let line_said = session_line(session, seen);
    let answers = answers::of_session(app, session);
    let (second, second_said) = match machine_offline(&format!("{key}-offline"), session, store, theme, away(app)) {
        Some(offline) => {
            (Some(offline.h(19.0).items_center()), session.machine.as_deref().and_then(|id| store.machine(id)).map(|machine| machine_text(&machine.listed, away(app))))
        }
        None if line_said.tone == LineTone::Asks => (Some(asks(key, &line_said, None, answers::reads_whole(&answers), theme)), Some(heard(&line_said, None))),
        None if !tags.is_empty() || suggested.is_some() => (Some(tags_line(key, tags, suggested, app)), Some(heard(&line_said, None))),
        None => (None, Some(heard(&line_said, None))),
    };
    let first = first_line(title, marks, (!hides(app, "time")).then(|| time(since.clone(), status, theme)), cache);
    let mark = status_tile(&format!("{key}-pin"), status, state, theme);
    let buttons = (!answers.is_empty()).then(|| answers::drawn(app, key, &answers, |button, part| ringed_part(button, app, key, part)));
    let helpers = (agents_shown(app) && !agents.is_empty()).then(|| agents_drawn(app, line, session, answers.len() + 1));
    // with nothing under the name, they take that place
    let (beside, below) = if second.is_none() { (helpers, None) } else { (None, helpers.map(|helpers| helpers.pl(BESIDE).pr(8.0).pb(6.0).mt(-3.0))) };
    let mark = if beside.is_some() { mark.mt(3.0) } else { mark };
    let goes_on = line_said.tone == LineTone::Asks || beside.is_some();
    let item = item(if gone { mark.opacity(0.5) } else { mark }, goes_on, [Some(first), second, buttons, beside].into_iter().flatten());
    let card = ringed(ground(col().w_full().radius(sizes::RADIUS_MD).child(item).children(below), app, key, active(app, &session.id)), app, key, 0, 2.0);
    let id = session.id.clone();
    let area = alive(col().px(8.0).child(card), key, &session.id, move |app, alone, tx| super::pressed(app, &id, alone, tx));
    let area = card::opens(area, key);
    let area = if session.trigger.is_none() { carried(area, app, key, Carried::Session(session.id.clone())) } else { area };
    let other = if name == session.name { "" } else { &session.name };
    let label = [name, other, state].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
    let mut said = tags.to_vec();
    said.extend(suggested.map(|tag| format!("{tag} ?")));
    said.extend(pinned.then(|| words.pinned.to_owned()));
    said.extend(second_said);
    said.push(since);
    (true, area.label(label).description(said.join(", ")).checked(shown(app, &session.id)).focus_selected(false))
}

fn agents_drawn(app: &Snowkite, line: &Line, session: &Session, part: usize) -> El {
    let c = &app.look.theme.colors;
    let words = &t().session.list;
    let agents = &session.subagents;
    let all = app.sessions.unfolded.contains(&session.id);
    let mut lines = col().key(format!("{}-agents", line.key)).w_full();
    for agent in agents.iter().take(if all { agents.len() } else { AGENTS_SHOWN }) {
        let task = agent.task.as_deref().filter(|task| !task.is_empty() && *task != agent.name);
        let font = if task.is_some() { TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD) } else { sizes::LABEL };
        let name = text(agent.name.clone()).font(font).color(c.text_secondary).truncate();
        let name = if task.is_some() { name.shrink_by(0.0) } else { name.shrink().min_w(0.0) };
        let task = task.map(|task| text(task.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0));
        let dot = dot(c.working).mr(5.0);
        lines = lines.child(row().w_full().h(21.6).gap(6.0).items_center().child(dot).child(name).children(task));
    }
    if agents.len() > AGENTS_SHOWN {
        let said = if all { words.agents_less.to_owned() } else { (words.agents_more)((agents.len() - AGENTS_SHOWN) as f64) };
        let id = session.id.clone();
        let more = row().key(part_key(&line.key, part)).w_fit().h(21.6).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).role("button").label(said.clone());
        let more = more.expanded(all).hover_group().child(text(said).font(sizes::LABEL).color(c.text_muted).group_color(c.text));
        let more = more.on_press(move |app: &mut Snowkite, _: &mut Tx| super::unfold(app, &id)).focusable(false);
        lines = lines.child(ringed(more, app, &line.key, part, 0.0));
    }
    lines
}

fn run_row(app: &Snowkite, line: &Line, run: &str, front: &Session, pinned: bool, fitted: Option<&Fitted>) -> (bool, El) {
    let theme = &app.look.theme;
    let (c, key) = (&theme.colors, line.key.as_str());
    if app.sessions.naming.of.as_ref().is_some_and(|of| matches!(of, Named::Run(id) if id == run)) {
        return (false, col().px(8.0).child(naming::session_field(app)));
    }
    let face = face_of_run(app, run, front);
    let on = face.own.iter().any(|session| active(app, &session.id));
    let name = fitted.and_then(|fitted| fitted.title.clone()).unwrap_or_else(|| plain(format!("{key}-title"), &face.name, NAME, c.text_secondary));
    let since = age(app, front);
    let answers = answers::of_run(app, run, &face);
    let mut marks: Vec<El> = pin(pinned, theme).into_iter().collect();
    marks.extend(pull_request_brief(&format!("{key}-pr"), &face.pull_requests, theme).filter(|_| !hides(app, "pulls")));
    let second = if face.line.tone == LineTone::Asks {
        Some(asks(key, &face.line, face.who(), answers::reads_whole(&answers), theme))
    } else if face.tags.is_empty() || hides(app, "tags") {
        None
    } else {
        Some(tags_line(key, &face.tags, None, app))
    };
    let first = first_line(name, marks, (!hides(app, "time")).then(|| time(since.clone(), face.status, theme)), None);
    let mark = status_tile(&format!("{key}-pin"), face.status, &face.state, theme);
    let buttons = (!answers.is_empty()).then(|| answers::drawn(app, key, &answers, |button, part| ringed_part(button, app, key, part)));
    let item = item(mark, face.line.tone == LineTone::Asks, [Some(first), second, buttons].into_iter().flatten());
    let card = ground(row().w_full().items_center().radius(sizes::RADIUS_MD).child(item), app, key, on);
    let card = ringed(card, app, key, 0, 2.0);
    let (id, target, known) = (run.to_owned(), face.target.clone(), face.known);
    let area =
        alive(col().px(8.0).child(card), key, &front.id, move |app, alone, tx| if known && !alone { open_run(app, &id, &target, tx) } else { open(app, &target, alone, tx) });
    let area = card::opens(area, key);
    let area = if front.trigger.is_none() { carried(area, app, key, Carried::Session(front.id.clone())) } else { area };
    let mut said = face.tags.clone();
    said.extend(pinned.then(|| t().session.list.pinned.to_owned()));
    said.extend([heard(&face.line, face.who()), since]);
    let open = face.own.iter().any(|session| shown(app, &session.id));
    (true, area.label(format!("{}, {}", face.name, face.state)).description(said.join(", ")).checked(open).focus_selected(false))
}

/// What rests: one line, its name and since when.
pub fn resting(app: &Snowkite, at: usize, fitted: &HashMap<String, Fitted>) -> El {
    let list = &app.sessions;
    let Some(session) = list.resting.get(at).and_then(|id| session(app, id)) else { return el() };
    let (store, theme) = (&app.state.store, &app.look.theme);
    let key = session.id.as_str();
    if list.naming.of == Some(Named::Session(session.id.clone())) {
        return col().w_full().px(8.0).pb(1.0).child(naming::session_field(app));
    }
    let name = display_name(&session.name, session.title.as_deref());
    let title = fitted.get(key).and_then(|fitted| fitted.title.clone());
    let title = title.unwrap_or_else(|| plain(format!("{key}-title"), name, sizes::BODY, theme.colors.text_secondary));
    let since = age(app, session);
    let title = title.shrink_by(1.0);
    let badge = machine_mark(&format!("{key}-machine"), session, store, theme, away(app));
    let item = row().w_full().h(sizes::HEIGHT).px(8.0).gap(10.0).items_center().radius(sizes::RADIUS_MD);
    let item = item.child(title).children(badge).child(el().grow(1.0).min_w(0.0)).child(time(since.clone(), None, theme));
    let item = ringed(ground(item, app, key, active(app, key)), app, key, 0, 2.0);
    let id = session.id.clone();
    let area = alive(col().w_full().px(8.0).pb(1.0).child(item), key, key, move |app, alone, tx| open(app, &id, alone, tx));
    let label = format!("{name}, {}", t().composer.composer.resting);
    area.role("option").label(label).description(since).checked(shown(app, key)).focus_selected(false).position_in_set(at + 1, list.resting.len())
}
