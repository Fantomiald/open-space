//! The list of the tools (`src/command/ToolsTab.tsx`): the field that leads to one, those at hand, then those of the
//! catalogue.

use rune::{Color, Cursor, Cx, El, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, ConnectionDo, FoundServer, Preferences, ToolKind, ToolServerKind};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{CatalogTool, NO_CONNECTION, TOOL_CATEGORIES, ToolCategory, ToolSummary, choose_connection, hide_server};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::catalog::catalog_agent;
use snowkite_core::state::tools::{ShownTool, ToolAsk, in_language, is_github, matches_tool, tool_ask};

use super::read::{Page, is_local};
use super::{add, close_panel, connect, install, keep, map, open_panel, panel, sign_in, tell, turn_github, words};
use crate::icons::tools::{Tile, tool_logo};
use crate::kit::sheet::{self, Around};
use crate::kit::shown::waiting;
use crate::kit::{Button, Choice, Create, Field, dot, frames, icon_button, segmented, switch};
use crate::screens::mods::page::list::looked_for;
use crate::screens::mods::page::{Describe, DescribeWords};
use crate::screens::shared::place::{self, Example, Room, Said};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// `MAX_CUSTOM_COMMAND`, shared/custom-command.ts: the longest of what the field takes.
const MAX_ASKED: usize = 1000;

pub fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = Page::new(app);
    let theme = page.theme;
    let said = &words().tools;
    let mut layer = vec![];
    let panel = match &app.tools_page.adding {
        Some(adding) => Some(add::panel(app, adding)),
        None => panel::panel(&page, &mut layer),
    };
    let room = place::room("addons", cx);
    let add = Create::new("tools-add", words().add_server).help(words().server.title).on_press(|app: &mut Snowkite, tx: &mut Tx| add::open(app, tx), theme);
    let field = Describe {
        key: "tools-ask",
        words: DescribeWords { title: said.ask.title, label: Some(said.ask.label), send: said.ask.send, busy: "", follow: "", asking: "", see: "" },
        writer: None,
        value: &app.tools_page.asked_for,
        edit: |app| &mut app.tools_page.asked_for,
        send: ask,
        named: false,
        most: MAX_ASKED,
        idea: None,
    };
    let ideas: Vec<Example> = said.examples.iter().map(|each| Example { logo: Some(each.logo), words: each.words }).collect();
    let ideas = place::examples("tools-ask", &ideas, |app| &mut app.tools_page.asked_for, theme);
    let inside = room.column() - 2.0 * sizes::BORDER;
    let map = (!room.narrow()).then(|| frames::block(theme).mt(20.0).child(map::map(&page, inside, cx)));
    let content = col().key("tools-page").w_full().child(field.build(app).mt(22.0)).child(ideas).children(map).children(groups(&page, room));
    let shown = Said { key: "addons", title: words().tools_title, note: said.intro, action: Some(add) };
    crate::kit::over(place::page(app, shown, panel, |app, _| close_panel(app), content, cx), layer)
}

/// Goes where what is typed leads: a tool, a server to add with what is known of it, else a search.
fn ask(app: &mut Snowkite, tx: &mut Tx) {
    let asked = js::trim(&app.tools_page.asked_for.text).to_owned();
    if asked.is_empty() {
        return;
    }
    let answer = tool_ask(&asked, &Page::new(app).installed);
    app.tools_page.asked_for = TextEdit::default();
    match answer {
        ToolAsk::Tool(key) => open_panel(app, &key),
        ToolAsk::Address { name, url } => add::open_address(app, &name, &url, tx),
        ToolAsk::Command { name, command } => add::open_command(app, &name, &command, tx),
        ToolAsk::Search(query) => {
            app.tools_page.connected_only = false;
            app.tools_page.query = TextEdit::new(query);
        }
    }
}

fn category(category: ToolCategory) -> &'static str {
    let said = &words().tools.categories;
    match category {
        ToolCategory::Code => said.code,
        ToolCategory::Project => said.project,
        ToolCategory::Knowledge => said.knowledge,
        ToolCategory::Product => said.product,
    }
}

fn groups(page: &Page, room: Room) -> Vec<El> {
    let said = &words().tools;
    let query = page.app.tools_page.query.text.as_str();
    let words_of = |tool: &CatalogTool| vec![in_language(&tool.name), in_language(&tool.line), category(tool.category)];
    let is_wanted = |one: &&ShownTool| {
        let Some(tool) = one.tool else { return matches_tool(query, &[one.name(), said.own]) };
        let mut held = words_of(tool);
        held.extend(one.server.map(|server| server.name.as_str()));
        held.extend(one.connected.into_iter().flat_map(|tool| tool.connections.iter().map(|each| each.label.as_str())));
        matches_tool(query, &held)
    };
    let only = page.app.tools_page.connected_only;
    let mine: Vec<&ShownTool> = page.installed.iter().filter(is_wanted).filter(|one| !only || used(page, one)).collect();
    // with none that answers, those to connect are what there is to show
    let only = only && !mine.is_empty();
    let offers = if only { &[][..] } else { &page.offered };
    let others: Vec<_> = offers.iter().copied().filter(|tool| matches_tool(query, &words_of(tool))).collect();
    let some = !mine.is_empty();
    let rows = some.then(|| lines(mine.into_iter().map(|one| installed(page, one)), page.theme).key("tools-installed").role("list").label(said.installed));
    let alone =
        (page.app.tools_page.connected_only && !some && js::trim(query).is_empty()).then(|| text(said.none_on).font(sizes::BODY).color(page.theme.colors.text_muted).wrap());
    let mut groups = vec![col().w_full().pt(22.0).gap(10.0).child(bar(page)).children(rows).children(alone)];
    let agent = |from: &str| {
        let own = page.preferences.agents.iter().flatten().any(|added| added.id == from);
        catalog_agent(from).filter(|_| !own).map_or_else(|| agent_name(from, page.preferences), |known| known.name.clone())
    };
    let found: Vec<El> = page
        .state
        .into_iter()
        .filter(|_| !only)
        .flat_map(|state| &state.found)
        .filter(|each| matches_tool(query, &[&each.name, &agent(&each.from)]))
        .map(|each| found_line(page, each, &agent(&each.from)))
        .collect();
    let none = !some && found.is_empty() && others.is_empty();
    if !found.is_empty() {
        let around = Around { count: Some(found.len()), ..Around::default() };
        let list = lines(found, page.theme).key("tools-found").role("list").label(said.found);
        groups.push(sheet::group_with("found", Some(said.found), around, list, page.theme).pt(4.0));
    }
    if !others.is_empty() {
        let looked_for = !js::trim(query).is_empty();
        let held = if looked_for { KINDS[0] } else { KINDS[page.app.tools_page.kind] };
        let tiles = others.iter().filter(|tool| held.contains(&tool.category)).map(|tool| offered(page, tool)).collect();
        let list = frames::tiles(tiles, room.tiles()).key("tools-offered").role("list").label(said.connectable);
        let around = Around { action: (!looked_for && !room.narrow()).then(|| kinds(page)), ..Around::default() };
        groups.push(sheet::group_with("offered", Some(said.connectable), around, list, page.theme).pt(4.0));
    }
    let searched = js::trim(query);
    if none && !searched.is_empty() {
        let add = Button::new("tools-none-add", words().server.title).icon(icons::plus()).on_press(|app: &mut Snowkite, tx: &mut Tx| add::open(app, tx));
        let none = frames::empty(icons::tools(), &(said.none)(searched), Some(said.none_text), page.theme);
        groups.push(col().w_full().py(32.0).items_center().child(none).child(add.build(page.theme)));
    }
    groups
}

/// What looks for a tool, and which ones show.
fn bar(page: &Page) -> El {
    let said = &words().tools;
    let search = Field::new("tools-search", said.search, &page.app.tools_page.query).search().placeholder(said.search).on_edit(|app: &mut Snowkite| &mut app.tools_page.query);
    let choices = vec![Choice::new("all", said.filters.all), Choice::new("on", said.filters.on)];
    let only = segmented("tools-filter", said.filter, choices, Some(usize::from(page.app.tools_page.connected_only)));
    let only = only.on_choose(|app: &mut Snowkite, at, _| app.tools_page.connected_only = at == 1).build(page.theme);
    let search = row().w(320.0).shrink().min_w(0.0).child(looked_for(search, page.theme));
    row().w_full().gap(12.0).items_center().justify_between().child(search).child(row().shrink_by(0.0).child(only))
}

/// The kinds of the tools to connect: what a team plans and writes with is one.
const KINDS: [&[ToolCategory]; 4] = [&TOOL_CATEGORIES, &[ToolCategory::Code], &[ToolCategory::Project, ToolCategory::Knowledge], &[ToolCategory::Product]];

fn kinds(page: &Page) -> El {
    let said = &words().tools.kind;
    let choices = [("all", said.all), ("code", said.code), ("team", said.team), ("product", said.product)].map(|(id, name)| Choice::new(id, name)).into();
    let all = segmented("tools-kind", words().tools.kinds, choices, Some(page.app.tools_page.kind));
    all.on_choose(|app: &mut Snowkite, at, _| app.tools_page.kind = at).build(page.theme)
}

/// What a line of the list says, and its mark.
fn says(logo: El, name: &str, line: &str, theme: &Theme) -> [El; 2] {
    let c = &theme.colors;
    let said = |words: &str, font: TextStyle, color: Color| text(words.to_owned()).font(font).color(color).truncate().w_full();
    let both = col().grow(1.0).min_w(0.0).gap(2.0);
    [logo, both.child(said(name, TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM), c.text).a11y_hidden()).child(said(line, sizes::SMALL, c.text_muted))]
}

/// What opens the panel of a tool, under what it holds.
fn opens(page: &Page, key: &str, name: &str, radius: f32) -> (bool, El) {
    let open = page.app.tools_page.opened.as_deref() == Some(key);
    let id = key.to_owned();
    let cover = el().key(format!("tool-{key}")).absolute(0.0, 0.0).w_full().h_full().radius(radius).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, page.theme.colors.focus);
    (open, headless::Button::new(cover).label(name.to_owned()).on_press(move |app: &mut Snowkite, _: &mut Tx| open_panel(app, &id)).build().expanded(open))
}

/// The lines of a block, a hairline from side to side between them.
fn lines(all: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let held = all.into_iter().enumerate().flat_map(|(at, one)| (at > 0).then(|| frames::line(theme)).into_iter().chain([one]));
    frames::block(theme).children(held.collect::<Vec<_>>())
}

/// A tool at hand, one of the lines of a block.
fn line(open: bool, cover: Option<El>, held: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let tint = theme.colors.tint_1;
    let line = col().w_full().role("listitem").children(cover).child(row().w_full().min_h(60.0).px(14.0).py(11.0).gap(12.0).items_center().children(held));
    if open { line.fill(tint) } else { line.hover_fill(tint) }
}

/// A tool to connect: a press opens its panel, and what is at its right is a control of its own.
fn tile(page: &Page, key: &str, name: &str, line: &str, logo: El, state: El) -> El {
    let (open, cover) = opens(page, key, name, sizes::RADIUS_LG);
    frames::tile(open, cover, says(logo, name, line, page.theme).into_iter().chain([state]), page.theme).hover_group()
}

/// A server one agent alone has, and what gives it to all of them.
fn found_line(page: &Page, found: &FoundServer, agent: &str) -> El {
    let said = &words().tools;
    let logo = tool_logo(found.tool.as_deref().or(found.logo.as_deref()), found.kind == ToolServerKind::Local, Tile::Middle, page.theme);
    let (from, name) = (found.from.clone(), found.name.clone());
    let give = Button::new(format!("found-{name}-give"), said.give).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &ClientMessage::ImportServer { from: from.clone(), name: name.clone() }, tx);
    });
    let give = give.build(page.theme).label((said.give_named)(&found.name)).shrink_by(0.0);
    let [logo, both] = says(logo, &found.name, &(said.found_in)(agent), page.theme);
    line(false, None, [logo, both, give], page.theme)
}

fn answers(page: &Page, one: &ShownTool) -> bool {
    matches!(page.summary(one), ToolSummary::On | ToolSummary::Some { .. } | ToolSummary::Connections { .. } | ToolSummary::Local)
}

/// Whether who uses it can be turned on and off from here: a command of Claude Code's own is always there.
fn turns(one: &ShownTool) -> bool {
    one.connected.is_some() || is_github(one.tool) || one.server.is_some_and(|server| server.kind != ToolKind::Local)
}

/// It answers, and some agent uses it.
fn used(page: &Page, one: &ShownTool) -> bool {
    answers(page, one) && (page.live(one) || !turns(one))
}

/// Gives a tool to every agent that may use it, or takes it from all of them: it stays signed in.
fn turn(app: &mut Snowkite, key: &str, on: bool, tx: &mut Tx) {
    let page = Page::new(app);
    let Some(one) = page.shown(key) else { return };
    let preferences = match (one.connected, one.server) {
        (Some(tool), _) => {
            let chosen = (!on).then_some(NO_CONNECTION);
            let uses = page.runners.iter().fold(page.preferences.tool_uses.clone(), |uses, runner| Some(choose_connection(uses.as_ref(), &runner.id, &tool.name, chosen)));
            Preferences { tool_uses: uses, ..Preferences::default() }
        }
        (_, Some(server)) => {
            let hidden = page.accounts.iter().fold(page.preferences.hidden_servers.clone(), |hidden, one| Some(hide_server(hidden.as_ref(), &one.id, &server.name, !on)));
            Preferences { hidden_servers: hidden, ..Preferences::default() }
        }
        _ => return turn_github(app, on, tx),
    };
    keep(app, preferences, tx);
}

fn installed(page: &Page, one: &ShownTool) -> El {
    let said = &words().tools;
    let about = one.tool.map_or(if is_local(one) { said.own_local } else { said.own_remote }, |tool| in_language(&tool.line));
    let summary = page.summary(one);
    let state = if summary == ToolSummary::SignedOut {
        let name = if is_github(one.tool) { said.finish } else { said.connect };
        let key = one.key.clone();
        // with one account or one connection there is nothing to choose: the sign-in starts at once
        let only = one.connected.and_then(|tool| <&[_; 1]>::try_from(&tool.connections[..]).ok()).map(|[only]| only.id.clone());
        let server = one.server.filter(|_| page.accounts.len() < 2).map(|server| (server.name.clone(), page.accounts.first().map(|one| one.id.clone()).unwrap_or_default()));
        let act = move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(id) = &only {
                connect(app, id, ConnectionDo::Login, tx);
            } else if let Some((name, account)) = &server {
                sign_in(app, name, account, tx);
            }
            open_panel(app, &key);
        };
        Button::new(format!("tool-{}-act", one.key), name).on_press(act).build(page.theme).shrink_by(0.0)
    } else if answers(page, one) && turns(one) {
        let (on, key) = (used(page, one), one.key.clone());
        let beside = match summary {
            _ if !on => Some(tool_state(ToolSummary::Off, page.theme)),
            ToolSummary::Some { .. } => Some(tool_state(summary, page.theme)),
            _ => None,
        };
        let turn = switch(format!("tool-{key}-use"), (said.r#use)(one.name()), on).on_change(move |app: &mut Snowkite, on, tx| turn(app, &key, on, tx));
        row().gap(12.0).items_center().shrink_by(0.0).children(beside).child(turn.build(page.theme))
    } else {
        tool_state(summary, page.theme)
    };
    let faint = answers(page, one) && !used(page, one);
    let (open, cover) = opens(page, &one.key, one.name(), 0.0);
    let [logo, both] = says(page.logo(one, Tile::Middle), one.name(), about, page.theme).map(|part| if faint { part.opacity(0.5) } else { part });
    line(open, Some(cover), [logo, both, state], page.theme)
}

fn offered(page: &Page, tool: &'static CatalogTool) -> El {
    let said = &words().tools;
    let name = in_language(&tool.name);
    let state = if page.working(tool.id) {
        waiting(said.states.installing, page.theme)
    } else {
        let add = icon_button(format!("tool-{}-add", tool.id), format!("{} {name}", said.install), icons::plus()).disabled(!page.claude && tool.claude_only);
        let add = add.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            install(app, tool, tx);
            open_panel(app, tool.id);
        });
        add.build(page.theme).group_opacity(0.0, 1.0)
    };
    tile(page, tool.id, name, in_language(&tool.line), tool_logo(Some(tool.id), false, Tile::Middle, page.theme), state)
}

/// A few words after a point of their colour, if any.
pub fn stated(said: &str, tone: Option<Color>, theme: &Theme) -> El {
    let dot = tone.map(dot);
    row().gap(6.0).items_center().shrink_by(0.0).children(dot).child(text(said.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted))
}

/// A tool at a glance.
pub fn tool_state(summary: ToolSummary, theme: &Theme) -> El {
    let said = &words().tools.states;
    let c = &theme.colors;
    match summary {
        ToolSummary::Busy => waiting(said.busy, theme),
        ToolSummary::Checking => waiting(said.checking, theme),
        ToolSummary::On => stated(said.on, Some(c.reply), theme),
        ToolSummary::Connections { count } => stated(&(said.connections)(count as f64), Some(c.reply), theme),
        ToolSummary::Some { on, of, waiting } => stated(&(said.some)(on as f64, of as f64), Some(if waiting { c.permission } else { c.reply }), theme),
        ToolSummary::SignedOut => stated(said.signed_out, Some(c.permission), theme),
        ToolSummary::Failed => stated(said.failed, Some(c.error), theme),
        ToolSummary::Local => stated(said.local, None, theme),
        ToolSummary::Off => stated(said.off, None, theme),
    }
}
