//! How the palette looks.

use rune::time::LocalTime;
use rune::{Cx, El, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless::{self, text_field::TextField};
use snowkite_core::help::format::{Locale, folder_name, without_marks};
use snowkite_core::help::media::is_small;
use snowkite_core::protocol::{Machine, MachineState, SearchAuthor, SearchHit, Session, TimeFormat};
use snowkite_core::rules::js;
use snowkite_core::rules::plain_formats::without_formats;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::locale;
use snowkite_core::state::list::search::{Filter, Found, GroupId, is_command_query};
use snowkite_core::state::list::worktrees::shown_folder;
use snowkite_core::state::thread::commands::typed_name;
use snowkite_core::words::t;

use super::find::{Findings, MOD_ACTION, RAIL_ACTION, SNIPPET_ACTION, searching, selected, with};
use super::keys::cap;
use super::{act, choose_filter, close, from_the_top, key, typed};
use crate::kit::shown::kbd;
use crate::kit::{Choice, digits, icon_button, segmented};
use crate::screens::rail::mod_mark;
use crate::screens::rail::saved_tags;
use crate::screens::shared::marks::{machine_badge, session_pin, session_title, snippet, tag_chips};
use crate::theme::sizes;
use crate::{Snowkite, icons};

pub const FIELD: &str = "palette-query";
pub const LIST: &str = "palette-list";

/// 34 rem inside its edge.
const HEIGHT: f32 = 546.0;
/// The widest a window is to have the palette at its top, without the keys at its foot.
pub const NARROW: f32 = 960.0;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);

const WEEKDAYS: [[&str; 7]; 2] = [["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."], ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]];
const MONTHS: [[&str; 12]; 2] = [
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
];

pub fn row_key(at: usize) -> String {
    format!("palette-{at}")
}

fn clock(at: LocalTime, locale: Locale, format: &TimeFormat) -> String {
    let twelve = *format == TimeFormat::H12 || *format != TimeFormat::H24 && locale == Locale::En;
    let (hour, half) = if twelve { ((at.hour + 11) % 12 + 1, if at.hour < 12 { " AM" } else { " PM" }) } else { (at.hour, "") };
    format!("{hour:02}:{:02}{half}", at.minute)
}

fn same_day(a: LocalTime, b: LocalTime) -> bool {
    (a.year, a.month, a.day) == (b.year, b.month, b.day)
}

/// "14:29" today, "lun. 19" this week, "3 oct." before, in the order of each language. `ago`: in milliseconds.
pub fn when(at: LocalTime, now: LocalTime, ago: f64, locale: Locale, format: &TimeFormat) -> String {
    let words = usize::from(locale == Locale::En);
    if same_day(at, now) {
        return clock(at, locale, format);
    }
    let (day, month) = (at.day, MONTHS[words][at.month as usize - 1]);
    if ago < 6.0 * 86_400_000.0 {
        // Sakamoto's: Sunday is 0
        let shift = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][at.month as usize - 1];
        let year = at.year - i32::from(at.month < 3);
        let weekday = WEEKDAYS[words][(year + year / 4 - year / 100 + year / 400 + shift + at.day as i32).rem_euclid(7) as usize];
        return if locale == Locale::En { format!("{day} {weekday}") } else { format!("{weekday} {day}") };
    }
    if locale == Locale::En { format!("{month} {day}") } else { format!("{day} {month}") }
}

fn plain(words: &str) -> String {
    without_marks(&without_formats(words))
}

/// A preview with its lines and its spaces run together, as a page shows them, and where what was found is in it.
pub fn on_one_line(hit: &SearchHit) -> (String, usize, usize) {
    let (start, end) = (hit.start as usize, (hit.start + hit.length) as usize);
    let (mut line, mut from, mut to, mut at) = (String::new(), 0, 0, 0);
    for letter in hit.snippet.chars() {
        if at == start {
            from = js::len(&line);
        }
        let space = letter.is_ascii_whitespace();
        if !space {
            line.push(letter);
        } else if !line.ends_with(' ') {
            line.push(' ');
        }
        at += letter.len_utf16();
        if at <= end {
            to = js::len(&line);
        }
    }
    (line, from, to.saturating_sub(from))
}

/// What is drawn of a result, and how it is read.
struct Line {
    said: String,
    before: Option<El>,
    first: Vec<El>,
    second: Option<El>,
}

struct Page<'a, 'c> {
    app: &'a Snowkite,
    cx: &'c Cx<Snowkite>,
    now: i64,
    format: TimeFormat,
}

impl Page<'_, '_> {
    fn small(&self, words: impl Into<String>) -> El {
        text(words.into()).font(sizes::SMALL).color(self.app.look.theme.colors.text_muted)
    }

    /// At the end of the line.
    fn end(&self, words: &str) -> El {
        row().grow(1.0).justify_end().child(digits(self.small(words)))
    }

    fn name(&self, words: &str) -> El {
        text(words.to_owned()).font(NAME).color(self.app.look.theme.colors.text).truncate().shrink().min_w(0.0)
    }

    fn icon(&self, icon: El, active: bool) -> Option<El> {
        let c = &self.app.look.theme.colors;
        let icon = icons::sized(icon, sizes::ICON_MD).color(if active { c.accent } else { c.text_muted });
        Some(row().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.glass_tint).child(icon))
    }

    fn since(&self, at: f64) -> String {
        when(LocalTime::at(at as i64), LocalTime::at(self.now), self.now as f64 - at, locale(), &self.format)
    }

    /// Since when a machine out of reach was last there.
    fn last_there(&self, machine: &Machine) -> Option<String> {
        if machine.state != MachineState::Offline {
            return None;
        }
        let Some(at) = machine.seen_at else { return Some(String::new()) };
        let (at, now, locale) = (LocalTime::at(at as i64), LocalTime::at(self.now), locale());
        let time = clock(at, locale, &self.format);
        let (first, second) = if locale == Locale::Fr { (at.day, at.month) } else { (at.month, at.day) };
        Some(if same_day(at, now) { time } else { format!("{first:02}/{second:02} {time}") })
    }

    /// The face, the title and the machine of a session, which a message it holds is shown under too.
    fn session(&self, at: usize, session: &Session, active: bool) -> (Option<El>, Vec<El>) {
        let (theme, store) = (&self.app.look.theme, &self.app.state.store);
        let pin = session_pin(&format!("palette-pin-{at}"), session, store.seen(), session.resting, None, true, theme);
        let title = session_title(&format!("palette-title-{at}"), session, NAME, theme.colors.text, active, self.cx).help(display_name(&session.name, session.title.as_deref()));
        let machine = machine_badge(&format!("palette-machine-{at}"), session, store, true, theme, |machine| self.last_there(machine));
        (Some(pin), [Some(title), machine].into_iter().flatten().collect())
    }

    fn message(&self, at: usize, session: &Session, hit: &SearchHit, active: bool) -> Line {
        let (theme, words) = (&self.app.look.theme, &t().search);
        let (before, mut first) = self.session(at, session, active);
        let who = match hit.who {
            SearchAuthor::User => Some(words.you),
            SearchAuthor::Agent => None,
            _ => Some(words.peer),
        };
        first.extend(who.map(|who| self.small(format!("· {who}"))));
        let since = self.since(hit.at);
        first.push(self.end(&since));
        let (line, start, length) = on_one_line(hit);
        let found = snippet(&format!("palette-snippet-{at}"), &line, start, length, sizes::SMALL, theme.colors.text_muted, theme);
        let title = session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name);
        let said = [Some(title), who, Some(since.as_str()), Some(line.as_str())].into_iter().flatten().collect::<Vec<_>>().join(", ");
        Line { said, before, first, second: Some(found.truncate()) }
    }

    fn line(&self, at: usize, found: &Found, active: bool) -> Line {
        let (theme, words) = (&self.app.look.theme, &t().search);
        match found {
            Found::Session { session } => {
                let (before, mut first) = self.session(at, session, active);
                let tags = session.tags.as_deref().unwrap_or_default();
                if !tags.is_empty() {
                    first.push(tag_chips(&format!("palette-tags-{at}"), tags, false, saved_tags(self.app), theme));
                }
                let since = self.since(session.state_since);
                first.push(self.end(&since));
                let folder = folder_name(shown_folder(session));
                let last = if session.last_message.is_empty() { String::new() } else { format!(" · {}", plain(&session.last_message)) };
                let title = session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name);
                let mut said = format!("{title}, {}, {since}, {folder}{last}", tags.join(", "));
                if tags.is_empty() {
                    said = format!("{title}, {since}, {folder}{last}");
                }
                Line { said, before, first, second: Some(self.small(format!("{folder}{last}")).truncate()) }
            }
            Found::Message { session, hit } => self.message(at, session, hit, active),
            Found::Pipeline { pipeline, request } => {
                let name = (words.launch_pipeline)(&pipeline.name);
                let hint = if request.is_empty() { words.type_request.to_owned() } else { (words.as_request)(request) };
                let agents = (words.agents)(pipeline.agents as f64);
                let mut first = vec![self.name(&name), self.small(hint.clone()).truncate().shrink().min_w(0.0), self.end(&agents)];
                if !request.is_empty() {
                    let modifier = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
                    let enter = icons::sized(icons::enter(), sizes::ICON_XS).color(theme.colors.text_secondary);
                    first.push(kbd(modifier, false, theme).child(enter));
                }
                Line { said: format!("{name}, {hint}, {agents}"), before: self.icon(icons::pipeline(), active), first, second: None }
            }
            Found::Command { command } => {
                let name = format!("/{}", typed_name(command));
                let written = text(name.clone()).font(NAME.mono()).color(theme.colors.text);
                let hint = command.argument_hint.as_ref().filter(|hint| !hint.is_empty());
                let description = command.description.as_ref().filter(|words| !words.is_empty());
                let shown = hint.map(|hint| text(hint.clone()).font(sizes::SMALL.mono()).color(theme.colors.text_muted).truncate().shrink().min_w(0.0));
                let said = [Some(&name), hint, description].into_iter().flatten().cloned().collect::<Vec<_>>().join(", ");
                Line { said, before: None, first: [Some(written), shown].into_iter().flatten().collect(), second: description.map(|words| self.small(words.clone()).truncate()) }
            }
            Found::Action { action } => {
                let ink = if active { self.app.look.theme.colors.accent } else { self.app.look.theme.colors.text_muted };
                let picture = match action.id.strip_prefix(MOD_ACTION) {
                    Some(id) => self.app.state.mods().iter().find(|each| each.id == id).map_or_else(icons::cost, |found| mod_mark(found, sizes::ICON_MD, ink)),
                    None if action.id.starts_with(RAIL_ACTION) => icons::rail(),
                    None if action.id.starts_with(SNIPPET_ACTION) => icons::notes(),
                    None => action_icon(&action.id),
                };
                Line { said: action.label.clone(), before: self.icon(picture, active), first: vec![self.name(&action.label)], second: None }
            }
            Found::Setting { entry } => Line {
                said: format!("{}, {}", entry.label, entry.section_label),
                before: self.icon(icons::settings(), active),
                first: vec![self.name(entry.label), self.end(entry.section_label)],
                second: None,
            },
        }
    }

    fn option(&self, at: usize, found: &Found, active: bool) -> El {
        let c = &self.app.look.theme.colors;
        let Line { said, before, first, second } = self.line(at, found, active);
        let words =
            col().grow(1.0).min_w(0.0).gap(2.0).child(row().w_full().min_w(0.0).gap(8.0).items_center().children(first)).children(second.map(|second| second.w_full().min_w(0.0)));
        let mut line = row().key(row_key(at)).w_full().px(12.0).py(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD);
        if active {
            line = line.fill(c.tint_2);
        }
        line.children(before.map(El::a11y_hidden))
            .child(words.a11y_hidden())
            .on_pointer_move(move |app: &mut Snowkite, _| app.palette.active = at)
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| act::pick(app, at, false, tx))
            .role("option")
            .label(said)
            .a11y_selected(active)
            .focusable(false)
    }
}

fn action_icon(id: &str) -> El {
    match id {
        "newSession" | "newAutomaton" => icons::plus(),
        "openFile" => icons::file(),
        "searchFiles" => icons::search(),
        "tools" => icons::mcp(),
        "mods" => icons::mods(),
        "pipelines" => icons::pipeline(),
        "dashboards" => icons::dashboard(),
        "usage" => icons::chart(),
        "rewind" => icons::week(),
        "settings" => icons::settings(),
        "board" => icons::notes(),
        "tidyWindows" => icons::tidy(),
        "recap" => icons::check(),
        "automata" => icons::automaton(),
        "shortcuts" => icons::keyboard(),
        "terminal" => icons::terminal(),
        "branches" => icons::branch(),
        "sound" => icons::sound(false),
        "notifications" => icons::bell(false),
        _ => icons::cost(),
    }
}

fn filter_id(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "all",
        Filter::Session => "session",
        Filter::Message => "message",
        Filter::Pipeline => "pipeline",
        Filter::Command => "command",
        Filter::Action => "action",
    }
}

fn heading(id: GroupId) -> &'static str {
    let words = &t().search.groups;
    match id {
        GroupId::Recent => words.recent,
        GroupId::Session => words.session,
        GroupId::Message => words.message,
        GroupId::Command => words.command,
        GroupId::Action => words.action,
        GroupId::Setting => words.setting,
        GroupId::Pipeline => words.pipeline,
    }
}

/// Under the field: where the commands go, or which kind is shown.
fn bar(page: &Page, found: &Findings, commands: bool, asking: bool) -> Option<El> {
    let (app, words) = (page.app, &t().search);
    let theme = &app.look.theme;
    let bar = row().w_full().flex_wrap().px(16.0).py(8.0).gap(8.0).items_center();
    if commands {
        let open = selected(app);
        let mut choices: Vec<Choice> = open.iter().map(|session| Choice::new("selected", session.name.clone())).collect();
        choices.push(Choice::new("new", words.new_session));
        let chosen = if app.palette.for_new { choices.len() - 1 } else { 0 };
        let last = choices.len() - 1;
        let choose = move |app: &mut Snowkite, at: usize, tx: &mut Tx| {
            app.palette.for_new = at == last;
            from_the_top(app, tx);
            tx.focus(FIELD, false);
        };
        return Some(bar.child(page.small(words.send_to)).child(segmented("palette-target", words.send_to, choices, Some(chosen)).on_choose(choose).build(theme)));
    }
    if js::trim(&app.palette.query.text).is_empty() {
        return None;
    }
    let chips = found.chips(Some(app.palette.filter));
    let chosen = chips.iter().position(|(filter, _)| *filter == app.palette.filter);
    let choices = chips.iter().map(|(filter, count)| Choice::new(filter_id(*filter), words.filters.get(filter_id(*filter)).unwrap_or_default()).count(count.to_string(), false));
    let kinds: Vec<Filter> = chips.iter().map(|(filter, _)| *filter).collect();
    let choose = move |app: &mut Snowkite, at: usize, tx: &mut Tx| {
        choose_filter(app, kinds[at], tx);
        tx.focus(FIELD, false);
    };
    let bar = bar.child(segmented("palette-filters", words.filters_label, choices.collect(), chosen).tabs().on_choose(choose).build(theme));
    Some(bar.children(asking.then(|| row().grow(1.0).justify_end().role("status").label(words.searching).child(page.small(words.searching).a11y_hidden()))))
}

fn list(page: &Page, found: &Findings, active: usize, commands: bool, asking: bool) -> El {
    let (app, words) = (page.app, &t().search);
    let c = &app.look.theme.colors;
    let mut list = col().key(LIST).w_full().grow(1.0).min_h(0.0).padding(8.0).scroll(ScrollSpec::default()).role("listbox").label(words.results);
    let mut at = 0;
    for (order, group) in found.groups.iter().enumerate() {
        let title = heading(group.id);
        let head = text(title).font(sizes::LABEL).color(c.text_muted).a11y_hidden();
        let head = row().w_full().px(12.0).pt(8.0).pb(4.0).fill(c.work).child(head).sticky_top(0.0);
        let mut body = col().key(format!("palette-group-{title}")).w_full().role("group").label(title).child(head);
        if order > 0 {
            body = body.pt(8.0);
        }
        for result in &group.results {
            body = body.child(page.option(at, &result.found, at == active));
            at += 1;
        }
        list = list.child(body);
    }
    if at == 0 && !asking {
        let typed = js::trim(&app.palette.query.text);
        let said = if commands { words.no_command.to_owned() } else { (words.no_result)(typed) };
        let line = |words: String, ink| text(words).font(sizes::BODY).color(ink).wrap().max_w_full();
        let none = col().key("palette-none").w_full().grow(1.0).px(16.0).py(40.0).gap(4.0).justify_center().items_center().role("status").child(line(said, c.text));
        list = list.child(none.children((!commands).then(|| line(words.no_result_hint.to_owned(), c.text_muted))));
    }
    list
}

fn foot(page: &Page, commands: bool) -> El {
    let (app, words) = (page.app, &t().search.keys);
    let theme = &app.look.theme;
    let hint = |caps: Vec<El>, said: &str| row().gap(4.0).items_center().children(caps).child(page.small(said));
    let key = |key: &str| kbd(key, false, theme);
    let mut foot = row().w_full().flex_wrap().px(16.0).py(8.0).gap(16.0).items_center();
    foot = foot.child(hint(vec![key("↑"), key("↓")], words.navigate)).child(hint(vec![cap(app, icons::enter())], words.open));
    if !js::trim(&app.palette.query.text).is_empty() {
        foot = foot.child(hint(vec![key("tab")], if commands { words.complete } else { words.filter }));
    }
    foot.child(hint(vec![key("esc")], words.close))
}

pub fn palette(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().search);
    let c = &theme.colors;
    let commands = is_command_query(&app.palette.query.text);
    let asking = searching(app);
    let format = app.state.store.preferences().and_then(|preferences| preferences.time_format.clone()).unwrap_or_default();
    let now = cx.unix_ms();
    let window = cx.window_size();
    let edge = || el().w_full().h(1.0).fill(c.tint_2);
    let body = with(app, |found| {
        let page = Page { app, cx, now, format };
        let active = app.palette.active.min(found.len().saturating_sub(1));
        let font = TextStyle::new(sizes::TEXT_LG, sizes::REGULAR).lh(sizes::TEXT_LG * sizes::LEADING);
        let mut field = TextField::input(&app.palette.query, font)
            .key(FIELD)
            .label(words.field)
            .placeholder(if commands { words.command_placeholder } else { words.placeholder }, c.text_muted)
            .on_edit(|app: &mut Snowkite| &mut app.palette.query)
            .on_change(typed)
            .on_key(key)
            .build()
            .color(c.text)
            .no_focus_ring()
            .autofocus()
            .role("combobox")
            .controls(LIST);
        if found.len() > 0 {
            field = field.active_descendant(row_key(active));
        }
        let head = row().w_full().px(16.0).py(12.0).gap(12.0).items_center();
        let head = head.child(icons::sized(icons::search(), sizes::ICON_MD).color(c.text_muted)).child(row().grow(1.0).min_w(0.0).py(8.0).child(field.w_full()));
        let cross = is_small(window.0).then(|| icon_button("palette-close", t().settings.close, icons::close()).on_press(close).build(theme));
        let head = head.children(cross);
        let mut body = col().w_full().h_full().min_h(0.0).child(head).child(edge());
        if let Some(bar) = bar(&page, found, commands, asking) {
            body = body.child(bar).child(edge());
        }
        let body = body.child(list(&page, found, active, commands, asking));
        if window.0 <= NARROW { body } else { body.child(edge()).child(foot(&page, commands)) }
    });
    dialog(app, &format!("palette-open-{}", app.palette.times), t().search.title, body, window, close)
}

/// As the kit's bare dialog, but at the top of a narrow window, where a list as tall as this one stays in sight.
pub fn dialog(app: &Snowkite, key: &str, title: &str, body: El, (width, height): (f32, f32), close: fn(&mut Snowkite, &mut Tx)) -> El {
    let c = &app.look.theme.colors;
    let side = if is_small(width) { sizes::GAP } else { sizes::GUTTER };
    let panel = col()
        .w(sizes::PALETTE_WIDTH.min(width - 2.0 * side))
        .h(HEIGHT.min(height - 2.0 * sizes::GUTTER))
        .radius(sizes::RADIUS_LG)
        .fill(c.work)
        .border(1.0, c.line)
        .clip_rounded(sizes::RADIUS_LG)
        .box_shadow(Shadow { x: 0.0, y: 24.0, blur: 64.0, spread: 0.0, color: c.shade_3, inset: false })
        .child(body);
    let place = if width <= NARROW { col().items_center().pt(sizes::GAP) } else { col().center() };
    let mut layer = vec![];
    crate::keys::modal_drawn();
    // one that opens while the last one still fades is another: the same key twice breaks Rune's order of painting
    headless::Dialog::new(key.to_owned())
        .open(true)
        .label(title.to_owned())
        .content(panel)
        .scrim(el().fill(c.shade_3).backdrop_blur(2.0))
        .layer_box(place)
        .on_close_tx(close)
        .build(&mut layer);
    el().absolute(0.0, 0.0).w_full().h_full().children(layer)
}
