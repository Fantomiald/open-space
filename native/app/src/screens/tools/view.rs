//! The list of the tools (`src/command/ToolsTab.tsx`): what the page is for with its search and its map, then those
//! installed, then those of the catalogue.

use rune::{Color, Cursor, Cx, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless::{self, text_field::TextField};
use snowkite_core::protocol::{ClientMessage, ConnectionDo, FoundServer, ToolServerKind};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{CatalogTool, TOOL_CATEGORIES, ToolCategory, ToolSummary};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::catalog::catalog_agent;
use snowkite_core::state::tools::{ShownTool, in_language, is_github, matches_tool};

use super::read::{Page, is_local};
use super::{Room, add, connect, install, map, open_panel, panel, room, shell, sign_in, tell, words};
use crate::icons::tools::{Tile, tool_logo};
use crate::kit::{Button, Tone, digits, frames, icon_button};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = Page::new(app);
    let theme = page.theme;
    let mut layer = vec![];
    let panel = panel::panel(&page, &mut layer);
    let room = room(panel.is_some(), cx);
    let add = |app: &mut Snowkite, tx: &mut Tx| add::open(app, tx);
    // in a narrow page, the plus alone
    let action = if room.width <= 432.0 {
        icon_button("tools-add", words().add_server, icons::plus())
    } else {
        Button::new("tools-add", words().add_server).tone(Tone::Quiet).icon(icons::plus())
    };
    let action = action.help(words().server.title).on_press(add).build(theme);
    let content = col().key("tools-page").w_full().child(hero(&page, room, cx)).children(groups(&page, room));
    crate::kit::over(shell(app, words().tools_title, Some(action), panel, content, cx), layer)
}

fn hero(page: &Page, room: Room, cx: &Cx<Snowkite>) -> El {
    let c = &page.theme.colors;
    let said = &words().tools;
    let (size, narrow) = (if room.narrow() { sizes::TEXT_XL } else { 26.0 }, room.narrow());
    let title = text(said.heading).font(TextStyle::new(size, sizes::SEMIBOLD).lh(size * 1.25).tracking(-0.025 * size)).color(c.text).wrap().w_full().role("heading");
    let intro = text(said.intro).font(sizes::READING.lh(sizes::TEXT_MD * 1.5)).color(c.text_muted).wrap().w_full().max_w(416.0);
    let search = search(page).mt(20.0);
    let left = col().min_w(0.0).child(title).child(intro.mt(8.0)).child(if narrow { search } else { search.max_w(400.0) });
    if narrow {
        return left.w_full().pt(28.0).pb(32.0);
    }
    // the half of what the content has, its sides and the gap left out
    let half = ((room.width.min(1080.0) - 64.0 - 32.0) / 2.0).max(1.0);
    let right = row().grow(1.0).flex_basis(0.0).min_w(0.0).justify_end().child(map::map(page, half, cx));
    row().w_full().min_h(248.0).gap(32.0).items_center().child(left.grow(1.0).flex_basis(0.0)).child(right)
}

fn search(page: &Page) -> El {
    let c = &page.theme.colors;
    let said = words().tools.search;
    let input = TextField::input(&page.app.tools_page.query, sizes::BODY)
        .key("tools-search")
        .label(said)
        .placeholder(said, c.text_muted)
        .on_edit(|app: &mut Snowkite| &mut app.tools_page.query);
    let input = input.build().role("searchbox").color(c.text).no_focus_ring().spellcheck(false).grow(1.0).min_w(0.0);
    let ground = row().key("tools-search-box").w_full().h(sizes::HEIGHT_LARGE).px(12.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line);
    let ground = ground.focus_within_ring(1.0, -1.0, c.accent.alpha(0.6)).child(icons::sized(icons::search(), icons::SIZE).color(c.text_muted)).child(input);
    col().w_full().radius(sizes::RADIUS_MD).focus_within_ring(3.0, 0.0, c.accent.alpha(0.14)).child(ground)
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
        return groups;
    }
    groups.into_iter().enumerate().map(|(at, group)| if at == 0 { group } else { group.mt(32.0) }).collect()
}

fn group(key: &str, title: &str, count: Option<usize>, tiles: Vec<El>, room: Room, theme: &Theme) -> El {
    let c = &theme.colors;
    let head = row().w_full().pb(8.0).gap(8.0).items_center().child(text(title.to_owned()).font(sizes::STRONG).color(c.text).role("heading"));
    let head = head.children(count.map(|count| digits(text(count.to_string()).font(sizes::SMALL)).color(c.text_muted)));
    let columns = room.columns();
    let mut lines = col().w_full().gap(2.0);
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        let mut line: Vec<El> = tiles.by_ref().take(columns).map(|tile| tile.grow(1.0).flex_basis(0.0)).collect();
        // the last line keeps the width of the others
        line.resize_with(columns, || el().padding(10.0).grow(1.0).flex_basis(0.0));
        lines = lines.child(row().w_full().gap(12.0).children(line));
    }
    let list = row().mt(8.0).mx(-10.0).child(lines.role("list").label(title.to_owned()));
    col().key(format!("tools-{key}")).w_full().role("region").label(title.to_owned()).child(head).child(frames::line(theme)).child(list)
}

/// A tool of the list: a press opens its panel, and what is at its right is a control of its own.
fn tile(page: &Page, key: &str, name: &str, line: &str, logo: El, state: El) -> El {
    let c = &page.theme.colors;
    let open = page.app.tools_page.opened.as_deref() == Some(key);
    let id = key.to_owned();
    let cover = el().key(format!("tool-{key}")).absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let cover = if open { cover.fill(c.tint_2) } else { cover.group_fill(c.tint_1) };
    let cover = headless::Button::new(cover).label(name.to_owned()).on_press(move |app: &mut Snowkite, _: &mut Tx| open_panel(app, &id)).build().expanded(open);
    let said = |words: &str, font: TextStyle, color: Color| text(words.to_owned()).font(font).color(color).truncate().w_full();
    let both = col().grow(1.0).min_w(0.0).gap(2.0);
    let both = both.child(said(name, TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM), c.text).a11y_hidden()).child(said(line, sizes::SMALL, c.text_muted));
    row().min_w(0.0).padding(10.0).gap(12.0).items_center().hover_group().role("listitem").child(cover).child(logo).child(both).child(state)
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
    row()
        .min_w(0.0)
        .padding(10.0)
        .gap(12.0)
        .items_center()
        .role("listitem")
        .child(logo)
        .child(both)
        .child(give.build(page.theme).label((said.give_named)(&found.name)).shrink_by(0.0))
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

/// Something under way, in a few words.
pub fn waiting(said: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let mark = icons::sized(icons::starting(), sizes::ICON_XS).color(c.text_muted);
    row().gap(6.0).items_center().shrink_by(0.0).role("status").label(said.to_owned()).child(mark).child(text(said.to_owned()).font(sizes::SMALL).color(c.text_muted).a11y_hidden())
}

/// A few words after a point of their colour, if any.
pub fn stated(said: &str, tone: Option<Color>, theme: &Theme) -> El {
    let dot = tone.map(|tone| el().size(6.0, 6.0).radius(3.0).shrink_by(0.0).fill(tone));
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
