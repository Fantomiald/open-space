//! The page: what is asked of an agent, what to look at, the automations as a list or in groups, and the panel over it.

use rune::{Cursor, Cx, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, folder_name};
use snowkite_core::protocol::{Trigger, TriggerAuthor};
use snowkite_core::rules::js;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::NEW_AUTOMATION;
use snowkite_core::state::teams::board::{FEW, FILTERS, StartGroup, by_folder, by_start, last_tones, matches_filter, says};
use snowkite_core::state::thread::search::fold_query;
use snowkite_core::words::t;

use super::clock::day_of;
use super::rows::{self, Look, TILE, icon_size, kind_icon, tile};
use super::runs::{self, MEDIUM};
use super::{Board, Order, UNFOLDED, View, close, create, describe, filter, outside, panel, pause_all, restore, show_view, templates, watch};
use crate::kit::over::{Opt, over, select};
use crate::kit::{Button, Choice, Create, Field, digits, frames, icon_button, segmented, sheet};
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::mods::page::{Asked, Describe, DescribeWords};
use crate::screens::shared::filed::{self, Groups, Spot};
use crate::screens::shared::marks::can_set;
use crate::screens::shared::place::{self, Example, Room, Said};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons};

/// The page, for its frame, what scrolls in it and its panel.
pub(super) const PAGE: &str = "automations";
/// What may be asked of an agent, as long as for a mod.
const MAX_REQUEST: usize = 2000;
/// How wide the list of filters is, closed.
const FILTER: f32 = 144.0;
/// Under it, a row has no room for how its last runs ended.
const BARS: f32 = 620.0;
/// Over the title of what is in the list, and over that of another part of the page.
const ABOVE: f32 = 22.0;
/// The same after the bar, which has its own room under it.
pub(super) const UNDER_BAR: f32 = 10.0;
pub(super) const APART: f32 = 32.0;
/// What the page has over and under the runs of another program.
const AROUND_OUTSIDE: f32 = 320.0;

/// The title of a part of the page: how many it holds, and what is done with it at the right.
pub(super) fn heading(title: &str, count: Option<usize>, action: Option<El>, theme: &Theme) -> El {
    heading_under(ABOVE, title, count, action, theme)
}

/// The same, `above` what is before it: another part is further than what belongs to it.
pub(super) fn heading_under(above: f32, title: &str, count: Option<usize>, action: Option<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let title = text(title.to_owned()).font(sheet::GROUP).color(c.text).truncate().shrink().role("heading");
    let count = count.map(|count| digits(text(count.to_string()).font(sizes::BODY)).color(c.text_muted));
    let line = row().w_full().min_h(20.0).gap(10.0).items_center().child(title).children(count);
    row().w_full().pt(above).pb(10.0).child(line.child(el().grow(1.0)).children(action))
}

/// A hairline over each but the first.
fn lined(all: Vec<El>, c: &Colors) -> Vec<El> {
    all.into_iter().enumerate().map(|(at, one)| if at == 0 { one } else { one.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2) }).collect()
}

/// The parts of the panel, each by its id and its name. The element of each is keyed `<key>-<id>`.
pub(super) fn tabs(key: &'static str, name: &str, all: Vec<(&'static str, &str)>, on: usize, theme: &Theme, choose: fn(&mut Snowkite, usize, &mut Tx)) -> El {
    let c = &theme.colors;
    let mut control = headless::Segmented::new(key).label(name.to_owned()).selected_opt(Some(on)).wrap(true).as_tabs();
    for (at, (id, name)) in all.into_iter().enumerate() {
        let ink = if at == on { c.text } else { c.text_muted };
        let body =
            row().key(format!("{key}-{id}")).h(sizes::HEIGHT).px(11.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
        let body = if at == on { body.fill(c.tint_2) } else { body.hover_group() };
        let body = body.child(text(name.to_owned()).font(MEDIUM).color(ink).group_color(c.text).nowrap().a11y_hidden());
        control = control.item(headless::SegmentedItem::new(id, name.to_owned()).visual(body));
    }
    let control = control.on_select_tx(move |app: &mut Snowkite, at, _: &str, tx| choose(app, at, tx));
    row().w_full().child(control.container(row().key(key).gap(2.0).max_w_full().scroll_x()).build())
}

/// The views there are, in their order.
fn views(board: &Board) -> Vec<View> {
    let mut views = vec![View::List, View::History];
    if board.outside() {
        views.push(View::Outside);
    }
    views
}

/// The views, and at their right what is looked for in the one shown.
fn bar(board: &Board, room: Room, views: &[View], view: View, layer: &mut Vec<El>) -> El {
    let (app, theme) = (board.app, board.theme);
    let words = &t().automata.board;
    let named = views.iter().map(|view| match view {
        View::List => Choice::new("list", words.views.list),
        View::History => Choice::new("history", words.views.history),
        View::Outside => Choice::new("outside", t().automata.tabs.runs),
    });
    let all = views.to_vec();
    let tabs = segmented("auto-view", t().automata.title, named.collect(), views.iter().position(|each| *each == view)).tabs();
    let tabs = tabs.on_choose(move |app: &mut Snowkite, at, tx: &mut Tx| show_view(app, all[at], tx)).build(theme);
    let (search, pick, new) = match view {
        View::List if !board.state.triggers.is_empty() => {
            let field = Field::new("auto-search", words.search, &app.automations.query).placeholder(words.search).search();
            let field = field.on_edit(|app: &mut Snowkite| &mut app.automations.query).build(theme);
            (Some(field), Some(filters(board, layer)), (!is_asked(app)).then(|| filed::new_button(app)).flatten())
        }
        View::History => (None, Some(runs::filters(board, layer)), None),
        _ => (None, None, None),
    };
    let pick = pick.map(|pick| row().w(FILTER).shrink_by(0.0).child(pick));
    if room.narrow() {
        let first = row().w_full().gap(8.0).items_center().justify_between().child(tabs).children(new);
        let looks = (search.is_some() || pick.is_some())
            .then(|| row().w_full().gap(8.0).items_center().children(search.map(|field| row().grow(1.0).min_w(0.0).child(field))).children(pick));
        return col().w_full().pt(20.0).pb(12.0).gap(8.0).child(first).children(looks);
    }
    let search = search.map(|field| row().w(288.0).shrink().min_w(0.0).child(field));
    row().w_full().pt(28.0).pb(12.0).gap(8.0).items_center().child(tabs).child(el().grow(1.0)).children(search).children(pick).children(new)
}

/// A list of filters, each with how many it holds.
pub(super) fn filter_list(name: &str, all: Vec<(&'static str, &str, usize)>, chosen: &str, board: &Board, choose: fn(&mut Snowkite, &str, &mut Tx), layer: &mut Vec<El>) -> El {
    let options = all.into_iter().map(|(id, name, count)| Opt::new(id, format!("{name} ({count})"))).collect();
    let pick = select("auto-filter", name, options, Some(chosen), board.app.automations.filtering).list_width(200.0).from_right();
    pick.on_open(|app: &mut Snowkite, open, _: &mut Tx| app.automations.filtering = open).on_choose(choose).build(board.theme, layer)
}

const FILTER_IDS: [&str; 5] = ["all", "cron", "webhook", "paused", "check"];

fn filters(board: &Board, layer: &mut Vec<El>) -> El {
    let names = &t().automata.board.filters;
    let names = [names.all, names.cron, names.webhook, names.paused, names.check];
    let tones = last_tones(&board.state.runs, board.app.state.sessions());
    let on = board.app.automations.filter;
    let count = |at: usize| board.state.triggers.iter().filter(|trigger| matches_filter(FILTERS[at], trigger, tones.get(trigger.id.as_str()).copied())).count();
    let all = (0..FILTERS.len()).map(|at| (at, count(at))).filter(|&(at, count)| at == 0 || at == on || count > 0);
    let all = all.map(|(at, count)| (FILTER_IDS[at], names[at], count)).collect();
    let choose = |app: &mut Snowkite, id: &str, _: &mut Tx| app.automations.filter = FILTER_IDS.iter().position(|each| *each == id).unwrap_or_default();
    filter_list(t().automata.board.filters_label, all, FILTER_IDS[on], board, choose, layer)
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let board = Board::of(app);
    let theme = board.theme;
    let room = place::room(PAGE, cx);
    let words = &t().automata.board;
    let all = board.state.triggers.len();
    let manages = board.can("saveTrigger");
    let views = views(&board);
    let view = if views.contains(&app.automations.view) { app.automations.view } else { View::List };

    let (mut content, mut layer) = (col().w_full(), vec![]);
    if manages && board.can("create") {
        content = content.child(ask(app));
    }
    if board.paused() {
        content = content.child(paused(&board));
    }
    if all > 0 || board.outside() {
        content = content.child(bar(&board, room, &views, view, &mut layer));
    }
    content = match view {
        View::Outside => content.child(outside::draw(&board, (cx.window_height() - AROUND_OUTSIDE).max(448.0))),
        View::History => content.child(runs::history(&board)),
        View::List if all == 0 && !manages => {
            let empty = &t().common.empty.automata;
            content.child(empty_in_halo(app, "auto-empty", icons::automaton(), empty.title, Some(empty.text), false, cx).py(48.0))
        }
        View::List => {
            let asked = all > 0 && is_asked(app);
            let list = (all > 0).then(|| automations(&board, room));
            let from = (manages && !asked).then(|| templates::draw(&board, room));
            content.children(list).children(from).children(if asked { None } else { deleted(&board) })
        }
    };

    let mut action = row().gap(8.0).items_center();
    if manages {
        let on = app.automations.editing.as_ref().is_some_and(|editing| editing.id.is_none());
        action = action.child(Create::new("auto-new", words.add).on(on).on_press(|app: &mut Snowkite, _: &mut Tx| create(app, None), theme));
    }
    let action = action.children(page_menu(&board, manages));
    let panel = panel::draw(&board, cx);
    let said = Said { key: PAGE, title: t().automata.title, note: words.note, action: Some(action) };
    over(place::page(app, said, panel, close, content, cx), layer)
}

/// The field where an automation is described, and how far the agent that makes it is.
fn ask(app: &Snowkite) -> El {
    let said = &t().automata.board.describe;
    let writer = app.state.teams.writer(NEW_AUTOMATION);
    let field = Describe {
        key: "auto-describe",
        words: DescribeWords { title: said.title, label: None, send: said.send, busy: said.busy, follow: said.follow, asking: said.asking, see: said.see },
        writer: writer.map(|writer| Asked { session_id: writer.session_id.as_deref(), request: &writer.request, step: writer.step }),
        edit: |app| &mut app.automations.request,
        value: &app.automations.request,
        send: describe,
        named: false,
        most: MAX_REQUEST,
        idea: None,
    };
    let examples: Vec<Example> = said.examples.iter().map(|each| Example { logo: Some(each.logo), words: each.words }).collect();
    let examples = place::examples("auto-describe", &examples, |app| &mut app.automations.request, &app.look.theme);
    col().w_full().pt(22.0).child(field.build(app)).child(examples)
}

/// Every automation is paused: nothing starts until they are resumed.
fn paused(board: &Board) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.board;
    let said = text(words.all_paused).font(sizes::SMALL).color(c.text_secondary).wrap().grow(1.0).min_w(0.0);
    let line = row().key("auto-paused").role("status").label(words.all_paused_short).w_full().pl(14.0).pr(10.0).py(8.0).gap(10.0).items_center();
    let line = line.radius(sizes::RADIUS_LG).fill(c.permission.alpha(0.09)).border(1.0, c.permission.alpha(0.4));
    let line = line.child(icons::sized(icons::pause(), sizes::ICON_SM).color(c.permission)).child(said);
    let resumes = can_set(&board.app.state.store, "automataPaused").then(|| {
        let resume = Button::new("auto-resume", words.resume_all).icon(icons::play());
        resume.on_press(|app: &mut Snowkite, tx: &mut Tx| pause_all(app, false, tx)).build(board.theme).shrink_by(0.0)
    });
    row().w_full().pt(16.0).child(line.children(resumes))
}

fn page_menu(board: &Board, manages: bool) -> Option<El> {
    let pauses = can_set(&board.app.state.store, "automataPaused");
    (pauses || manages).then(|| {
        menu_under("auto-page", icon_button("more", t().automata.board.more, icons::more()).build(board.theme), move |app: &Snowkite| {
            let words = &t().automata.board;
            let paused = app.state.store.preferences().and_then(|preferences| preferences.automata_paused).unwrap_or_default();
            let mut menu = MenuItems::new(words.more);
            if pauses {
                let all = Item::new(words.pause_all).key("auto-pause-all").icon(icons::pause()).checked(paused);
                menu = menu.item(all.on_select(move |app: &mut Snowkite, tx| pause_all(app, !paused, tx)));
            }
            if app.automations.view == View::List && app.state.teams.automations().triggers.len() > 1 {
                let (orders, on) = orders(app);
                let orders = orders.iter().map(|&(order, id, name)| {
                    Item::new(name).key(format!("auto-by-{id}")).radio(order == on).on_select(move |app: &mut Snowkite, _| app.automations.order = order)
                });
                menu = menu.item(Item::new(words.by.label).key("auto-by").icon(icons::clock()).submenu(orders.collect()));
            }
            if app.automations.view == View::List
                && !app.state.teams.automations().triggers.is_empty()
                && let Some(item) = filed::new_item(app)
            {
                menu = menu.item(item);
            }
            if manages {
                let settings =
                    |section: SettingsSection, row: Option<&'static str>| move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(section), row));
                menu = menu
                    .item(Item::new(words.account).key("auto-account").icon(icons::its_me()).on_select(settings(SettingsSection::Accounts, Some("automataAccount"))))
                    .item(Item::new(words.connections).key("auto-connections").icon(icons::message()).on_select(settings(SettingsSection::Connections, None)));
            }
            menu
        })
    })
}

/// How the list can be laid out, and how it is: folders are for many automations and no section.
fn orders(app: &Snowkite) -> (Vec<(Order, &'static str, &'static str)>, Order) {
    let by = &t().automata.board.by;
    let all = &app.state.teams.automations().triggers;
    let ids: Vec<&str> = all.iter().map(|trigger| trigger.id.as_str()).collect();
    let (names, on) = (vec![(Order::Folder, "folder", by.folder), (Order::Next, "next", by.next), (Order::Name, "name", by.name)], app.automations.order);
    if all.len() > FEW && !filed::sectioned(app, &ids) {
        return (names, on);
    }
    (names.into_iter().skip(1).collect(), if on == Order::Folder { Order::Next } else { on })
}

/// Something is searched, or only some are shown.
fn is_asked(app: &Snowkite) -> bool {
    app.automations.filter != 0 || !js::trim(&app.automations.query.text).is_empty()
}

fn automations(board: &Board, room: Room) -> El {
    let (app, state, theme) = (board.app, board.state, board.theme);
    let page = &app.automations;
    let words = &t().automata.board;
    let teams = &app.state.teams.pipelines().teams;
    let tones = last_tones(&state.runs, app.state.sessions());
    let fits = |filter, trigger: &Trigger| matches_filter(filter, trigger, tones.get(trigger.id.as_str()).copied());
    let bars = room.column() >= BARS;
    let body = col().key("auto-list").w_full();

    let needle = fold_query(&page.query.text);
    let shown: Vec<&Trigger> = board.sorted().into_iter().filter(|trigger| fits(filter(app), trigger) && says(trigger, teams, &needle)).collect();
    if is_asked(app) {
        let head = heading_under(UNDER_BAR, &(words.found)(shown.len() as f64), None, None, theme);
        if shown.is_empty() {
            let empty = &t().common.empty.automata_filtered;
            return body.child(head).child(frames::block(theme).child(frames::empty(icons::search(), empty.title, Some(empty.text), theme).py(32.0)));
        }
        let rows = shown.iter().enumerate().map(|(at, trigger)| rows::line(board, trigger, Look { thin: true, place: true, inside: false, bars, first: at == 0 }));
        return body.child(head).child(frames::block(theme).key("auto-rows").role("list").label(t().automata.title).children(rows.collect::<Vec<_>>()));
    }

    let many = state.triggers.len() > FEW;
    let (_, order) = orders(app);
    let found = |id: &str| shown.iter().find(|trigger| trigger.id == id).copied();
    let held = |ids: &[&str]| ids.iter().filter_map(|id| found(id)).collect::<Vec<&Trigger>>();
    let line = |id: &str, Spot { first, inside }: Spot| {
        let look = Look { thin: many, place: many && order != Order::Folder, inside: inside && many, bars, first };
        found(id).map_or_else(el, |trigger| rows::line(board, trigger, look))
    };
    let loose = |ids: &[&str], line: filed::Line| {
        let held = held(ids);
        folding(board, groups(board, &held), line)
    };
    let how = Groups {
        page: filed::Page::Automations,
        name: t().automata.title,
        role: "list",
        cards: None,
        end: &|ids| said_of(board, &held(ids)),
        loose: if folds(board, many, &shown) { Some(&loose) } else { None },
    };
    let ids: Vec<&str> = shown.iter().map(|trigger| trigger.id.as_str()).collect();
    let list = frames::block(theme).key("auto-rows").children(filed::groups(app, &ids, &line, &how));
    let list = filed::area(app, "auto-rows", list, t().automata.title);
    let watched = watch::watch(board, !bars);
    let head = watched.is_some().then(|| heading(words.all, Some(state.triggers.len()), None, theme));
    body.children(watched).children(head).child(list)
}

/// What the head of a group says of those it holds: how many are paused, and when the first one starts.
fn said_of(board: &Board, held: &[&Trigger]) -> Vec<El> {
    let c = &board.theme.colors;
    let words = &t().automata.board.group;
    let off = held.iter().filter(|trigger| !trigger.input.enabled).count();
    let paused = (off > 0 && off < held.len()).then(|| (words.paused)(off as f64));
    let next = held.iter().filter_map(|trigger| board.next(trigger)).min().filter(|_| !board.paused());
    let said: Vec<String> = paused.into_iter().chain(next.map(|_| words.next.to_owned())).collect();
    let said = (!said.is_empty()).then(|| digits(text(said.join(", ")).font(sizes::SMALL).color(c.text_muted).nowrap()));
    let time = next.map(|at| digits(text(board.clock.time(at)).font(sizes::LABEL).color(c.text).nowrap()));
    said.into_iter().chain(time).collect()
}

/// Automations together in the list: a folder, or when they start next.
struct Group<'a> {
    /// what it is kept open by
    id: String,
    name: String,
    icon: El,
    held: Vec<&'a Trigger>,
}

/// Whether those in no section are in groups of their own: many of them, in more than one.
fn folds(board: &Board, many: bool, held: &[&Trigger]) -> bool {
    many && groups(board, held).len() > 1
}

/// The groups of the automations in no section of the user, none by name.
fn groups<'a>(board: &Board<'a>, held: &[&'a Trigger]) -> Vec<Group<'a>> {
    let starts = &t().automata.board.starts;
    match board.app.automations.order {
        Order::Name => vec![],
        Order::Folder => by_folder(held, &board.app.state.teams.pipelines().teams)
            .into_iter()
            .map(|(folder, held)| {
                let name = Some(folder_name(folder)).filter(|name| !name.is_empty()).unwrap_or("-").to_owned();
                Group { id: folder.to_owned(), name, icon: icons::folder(), held }
            })
            .collect(),
        Order::Next => {
            let today = day_of(board.clock.now, board.clock.zone);
            by_start(held, |trigger| board.next(trigger).map(|at| day_of(at, board.clock.zone) - today))
                .into_iter()
                .map(|(group, held)| {
                    let (id, name, icon) = match group {
                        StartGroup::Today => ("today", starts.today, icons::clock()),
                        StartGroup::Tomorrow => ("tomorrow", starts.tomorrow, icons::clock()),
                        StartGroup::Later => ("later", starts.later, icons::clock()),
                        StartGroup::OnCall => ("onCall", starts.on_call, icons::webhook()),
                        StartGroup::Never => ("never", starts.never, icons::clock()),
                        StartGroup::Paused => ("paused", starts.paused, icons::pause()),
                    };
                    Group { id: format!(":{id}"), name: name.to_owned(), icon, held }
                })
                .collect()
        }
    }
}

fn folding(board: &Board, groups: Vec<Group>, line: filed::Line) -> El {
    let c = &board.theme.colors;
    let unfolded = unfolded(board.app);
    let groups = groups.into_iter().enumerate().map(|(at, Group { id, name, icon, held })| {
        let open = unfolded.contains(&id);
        let label = format!("{name}, {}", held.len());
        let head = filed::head(icon, &name, held.len(), Some(!open), said_of(board, &held), board.theme);
        let head = head.key(format!("auto-group-{at}")).cursor(Cursor::Pointer).hover_fill(c.tint_1).focus_ring(2.0, -2.0, c.focus);
        let head = headless::Button::new(head).label(label).on_press(move |app: &mut Snowkite, tx: &mut Tx| unfold(app, &id, tx)).build().expanded(open);
        let rows = open.then(|| {
            let rows = held.iter().enumerate().map(|(at, trigger)| line(&trigger.id, Spot { first: at == 0, inside: true }));
            filed::under(rows.collect(), &name, "list", board.theme)
        });
        let group = col().w_full().child(head).children(rows);
        if at == 0 { group } else { group.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2) }
    });
    col().w_full().children(groups.collect::<Vec<_>>())
}

/// The groups that are open: each is folded as long as nobody opened it.
fn unfolded(app: &Snowkite) -> Vec<String> {
    app.state.desk.kept(UNFOLDED).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

fn unfold(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let mut open = unfolded(app);
    let before = open.len();
    open.retain(|each| each != id);
    if open.len() == before {
        open.push(id.to_owned());
    }
    app.act(tx, |desk| desk.keep(UNFOLDED, open.into()));
}

pub fn author(by: &TriggerAuthor) -> String {
    let words = &t().automata.triggers.authors;
    match by {
        TriggerAuthor::Session { name } => (words.session)(name),
        TriggerAuthor::Messenger { name } => (words.messenger)(name),
        TriggerAuthor::External => words.external.to_owned(),
        TriggerAuthor::Page => words.page.to_owned(),
        TriggerAuthor::Restore => words.restore.to_owned(),
        TriggerAuthor::Other => "?".to_owned(),
    }
}

/// Those deleted lately, to bring one back.
fn deleted(board: &Board) -> Option<El> {
    if !board.can("saveTrigger") || board.state.deleted.is_empty() {
        return None;
    }
    let c = &board.theme.colors;
    let all = &t().automata.triggers;
    let words = &all.deleted;
    let rows = board.state.deleted.iter().map(|one| {
        let (id, at, name) = (one.trigger.id.clone(), one.at, one.trigger.input.name.clone());
        let by = (words.by)(&author(&one.by), &format::ago(&Words, board.clock.now - at as i64));
        let said = col().grow(1.0).min_w(0.0).gap(1.0);
        let said = said.child(text(name.clone()).font(MEDIUM).color(c.text_muted).truncate()).child(text(by).font(sizes::SMALL).color(c.text_muted).truncate());
        let button = icon_button(format!("restore-{id}"), format!("{} {name}", words.restore), icons::restore()).help((words.restore_hint)(&name));
        let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| restore(app, &id, at, tx)).build(board.theme);
        row()
            .key(format!("deleted-{}-{at}", one.trigger.id))
            .w_full()
            .min_h(52.0)
            .pl(14.0)
            .pr(10.0)
            .gap(12.0)
            .items_center()
            .role("listitem")
            .child(tile(icons::sized(kind_icon(&one.trigger), icon_size(TILE)).color(c.text_faint), TILE, None, c))
            .child(said)
            .child(button)
    });
    // the page says nothing of a refusal here: without it a press would seem to do nothing
    let refused = board.app.state.teams.trigger_error().map(|error| all.errors.get(error).unwrap_or(all.errors.invalid));
    let refused = refused.map(|why| text(why).font(sizes::SMALL).color(c.error).wrap().w_full().role("alert"));
    let list = frames::block(board.theme).role("list").label(words.title).children(lined(rows.collect(), c));
    Some(
        col()
            .key("auto-deleted")
            .w_full()
            .gap(4.0)
            .role("region")
            .label(words.title)
            .child(heading_under(APART, words.title, None, None, board.theme))
            .child(list)
            .children(refused),
    )
}
