//! The list of the tools (`src/command/ToolsTab.tsx`): what the page is for with its search and its map, then those
//! installed, then those of the catalogue.

use rune::{Color, Cursor, Cx, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, ConnectionDo, FoundServer, ToolServerKind};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{CatalogTool, TOOL_CATEGORIES, ToolCategory, ToolSummary};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::catalog::catalog_agent;
use snowkite_core::state::tools::{ShownTool, in_language, is_github, matches_tool};

use super::read::{Page, is_local};
use super::{Room, add, connect, install, map, open_panel, panel, room, shell, sign_in, tell, words};
use crate::icons::tools::{Tile, tool_logo};
use crate::kit::sheet::{self, Around};
use crate::kit::shown::waiting;
use crate::kit::{Button, Create, Field, Tone, dot, frames, icon_button};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = Page::new(app);
    let theme = page.theme;
    let mut layer = vec![];
    let panel = panel::panel(&page, &mut layer);
    let room = room(panel.is_some(), cx);
    let add = Create::new("tools-add", words().add_server).help(words().server.title).on_press(|app: &mut Snowkite, tx: &mut Tx| add::open(app, tx), theme);
    let search = Field::new("tools-search", words().tools.search, &app.tools_page.query)
        .search()
        .placeholder(words().tools.search)
        .on_edit(|app: &mut Snowkite| &mut app.tools_page.query)
        .build(theme);
    let (action, under) = if room.narrow() { (add, Some(search.mt(16.0))) } else { (row().gap(8.0).child(row().w(224.0).child(search)).child(add), None) };
    // what is looked for comes first
    let map = (!room.narrow() && js::trim(&app.tools_page.query.text).is_empty()).then(|| {
        let inside = room.column() - 2.0 * sizes::BORDER;
        frames::block(theme).mt(sheet::ABOVE).child(map::map(&page, inside, cx))
    });
    let content = col().key("tools-page").w_full().children(under).child(col().key("tools-map-place").w_full().children(map)).children(groups(&page, room));
    crate::kit::over(shell(app, words().tools_title, words().tools.intro, Some(action), panel, content, cx), layer)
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

/// What a tool of the page is among: its category, or the user's own.
pub fn among(tool: Option<&CatalogTool>) -> &'static str {
    tool.map_or(words().tools.own, |tool| category(tool.category))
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
    let mine: Vec<&ShownTool> = page.installed.iter().filter(is_wanted).collect();
    let others: Vec<_> = page.offered.iter().copied().filter(|tool| matches_tool(query, &words_of(tool))).collect();
    let mut groups = vec![];
    if !mine.is_empty() {
        let count = mine.len();
        groups.push(group("installed", said.installed, Some(count), mine.into_iter().map(|one| installed(page, one)).collect(), room, page.theme));
    }
    let agent = |from: &str| {
        let own = page.preferences.agents.iter().flatten().any(|added| added.id == from);
        catalog_agent(from).filter(|_| !own).map_or_else(|| agent_name(from, page.preferences), |known| known.name.clone())
    };
    let found: Vec<El> = page
        .state
        .into_iter()
        .flat_map(|state| &state.found)
        .filter(|each| matches_tool(query, &[&each.name, &agent(&each.from)]))
        .map(|each| found_tile(page, each, &agent(&each.from)))
        .collect();
    if !found.is_empty() {
        groups.push(group("found", said.found, Some(found.len()), found, room, page.theme));
    }
    for each in TOOL_CATEGORIES {
        let tiles: Vec<El> = others.iter().filter(|tool| tool.category == each).map(|tool| offered(page, tool)).collect();
        if !tiles.is_empty() {
            groups.push(group(category(each), category(each), None, tiles, room, page.theme));
        }
    }
    if groups.is_empty() {
        let add = Button::new("tools-none-add", words().server.title).icon(icons::plus()).on_press(|app: &mut Snowkite, tx: &mut Tx| add::open(app, tx)).build(page.theme);
        groups.push(col().w_full().py(32.0).items_center().child(frames::empty(icons::mcp(), &(said.none)(js::trim(query)), Some(said.none_text), page.theme)).child(add));
    }
    groups
}

fn group(key: &str, title: &str, count: Option<usize>, tiles: Vec<El>, room: Room, theme: &Theme) -> El {
    let list = frames::tiles(tiles, room.columns()).key(format!("tools-{key}")).role("list").label(title.to_owned());
    sheet::group_with(key, Some(title), Around { count, ..Around::default() }, list, theme)
}

/// A tool of the list: a press opens its panel, and what is at its right is a control of its own.
fn tile(page: &Page, key: &str, name: &str, line: &str, logo: El, state: El) -> El {
    let c = &page.theme.colors;
    let open = page.app.tools_page.opened.as_deref() == Some(key);
    let id = key.to_owned();
    let cover = el().key(format!("tool-{key}")).absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_LG).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let cover = headless::Button::new(cover).label(name.to_owned()).on_press(move |app: &mut Snowkite, _: &mut Tx| open_panel(app, &id)).build().expanded(open);
    let said = |words: &str, font: TextStyle, color: Color| text(words.to_owned()).font(font).color(color).truncate().w_full();
    let both = col().grow(1.0).min_w(0.0).gap(2.0);
    let both = both.child(said(name, TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM), c.text).a11y_hidden()).child(said(line, sizes::SMALL, c.text_muted));
    frames::tile(open, cover, [logo, both, state], page.theme)
}

/// A server one agent alone has, and what gives it to all of them.
fn found_tile(page: &Page, found: &FoundServer, agent: &str) -> El {
    let c = &page.theme.colors;
    let said = &words().tools;
    let logo = tool_logo(found.tool.as_deref().or(found.logo.as_deref()), found.kind == ToolServerKind::Local, Tile::Normal, page.theme);
    let (from, name) = (found.from.clone(), found.name.clone());
    let give = Button::new(format!("found-{name}-give"), said.give).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &ClientMessage::ImportServer { from: from.clone(), name: name.clone() }, tx);
    });
    let words = |words: &str, font: TextStyle, color: Color| text(words.to_owned()).font(font).color(color).truncate().w_full();
    let both = col().grow(1.0).min_w(0.0).gap(2.0).child(words(&found.name, TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM), c.text));
    let both = both.child(words(&(said.found_in)(agent), sizes::SMALL, c.text_muted));
    frames::tile(false, el(), [logo, both, give.build(page.theme).label((said.give_named)(&found.name)).shrink_by(0.0)], page.theme)
}

fn installed(page: &Page, one: &ShownTool) -> El {
    let said = &words().tools;
    let line = one.tool.map_or(if is_local(one) { said.own_local } else { said.own_remote }, |tool| in_language(&tool.line));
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
    } else {
        tool_state(summary, page.theme)
    };
    tile(page, &one.key, one.name(), line, page.logo(one, Tile::Normal), state)
}

fn offered(page: &Page, tool: &'static CatalogTool) -> El {
    let said = &words().tools;
    let name = in_language(&tool.name);
    let state = if page.working(tool.id) {
        waiting(said.states.installing, page.theme)
    } else {
        let add = icon_button(format!("tool-{}-add", tool.id), format!("{} {name}", said.install), icons::plus()).tone(Tone::Secondary).disabled(!page.claude && tool.claude_only);
        let add = add.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            install(app, tool, tx);
            open_panel(app, tool.id);
        });
        add.build(page.theme)
    };
    tile(page, tool.id, name, in_language(&tool.line), tool_logo(Some(tool.id), false, Tile::Normal, page.theme), state)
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
