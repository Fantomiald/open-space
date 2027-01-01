//! The page: what is asked for, the pipelines or the agents, and what to start from.

use rune::{Color, Cursor, Cx, El, Shape, TextEdit, TextStyle, Tx, canvas_with, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{Agent, LibraryAgent, PermissionMode, Team};
use snowkite_core::rules::js;
use snowkite_core::state::teams::NEW_AGENT;
use snowkite_core::state::teams::live::{LiveSize, Plan, plan_of};
use snowkite_core::state::teams::templates::{Base, team_of};
use snowkite_core::words::t;

use super::runs;
use super::{Asked, NEW, Tab, add_agent, allowed, ask, describe_agent, describe_new, detail, duplicate, pick, pipelines, show_agent, start, start_from, switch_to};
use crate::icons::marks::MarkSize;
use crate::kit::choices::{Choice, segmented};
use crate::kit::frames::{self, TILES, tiles};
use crate::kit::{Create, Field, icon_button, ring, sheet};
use crate::screens::accounts::agents;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::mods::page::{self as mods, DescribeWords};
use crate::screens::pipelines::graph;
use crate::screens::pipelines::live::{self, Acts, Fit};
use crate::screens::shared::filed;
use crate::screens::shared::marks::session_face;
use crate::screens::shared::place::{self, Example, Room, Said};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The ground of a card's drawing, and what is round it.
const FLOW: f32 = 104.0;
const INSET: f32 = 6.0;
const DOTS: f32 = 20.0;
const KINDS: [&str; 4] = ["all", "code", "product", "safety"];

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let watched = app.pipelines.watched.as_ref().and_then(|id| app.state.teams.pipelines().runs.iter().find(|run| run.id == *id));
    if let Some(run) = watched {
        return runs::watch(app, run, cx);
    }
    if let Some(one) = super::current(app).and_then(|id| app.pipelines.details.get(&id)) {
        return detail::draw(app, one, cx);
    }
    let page = &app.pipelines;
    let words = &t().teams;
    let room = place::room("pipelines", cx);
    let manages = allowed(app, "saveTeam");
    let of_agents = page.tab == Tab::Agents;
    let ran = !app.state.teams.pipelines().runs.is_empty();
    // with no run yet, what there is to launch
    let picks = page.tab == Tab::Pipelines || (page.tab == Tab::Runs && !ran);
    let action = manages.then(|| {
        let (key, name) = if of_agents { ("pipe-new-agent", words.agents.add) } else { ("pipe-new", words.add) };
        let press = move |app: &mut Snowkite, tx: &mut Tx| if of_agents { add_agent(app, tx) } else { start(app, tx) };
        Create::new(key, name).on_press(press, &app.look.theme)
    });
    let mut content = col().key("pipelines-page").w_full();
    if manages && page.tab == Tab::Pipelines {
        content = content.child(asks(app).pt(22.0)).child(place::examples("pipe-ask", &examples(), request, &app.look.theme));
    }
    if manages && of_agents {
        content = content.child(asks_agent(app).pt(22.0)).child(place::examples("agent-ask", &agent_examples(), agent_request, &app.look.theme));
    }
    content = content.child(bar(app, room));
    content = match page.tab {
        Tab::Agents => content.children(agent_tiles(app, room)),
        Tab::Runs if ran => content.child(runs::draw(app, None, room)),
        Tab::Runs => content.child(text(words.page.runs.none).font(sizes::BODY).color(app.look.theme.colors.text_muted).wrap().w_full().pb(16.0)),
        Tab::Pipelines => content,
    };
    if picks {
        content = content.children(yours(app, room, cx));
    }
    if manages && picks && js::trim(&page.query.text).is_empty() {
        content = content.child(templates(app, room, cx));
    }
    let agent = page.agent.as_ref().filter(|id| of_agents && agents::is_there(app, id));
    let panel = agent.map(|id| agents::library(app, id, cx));
    place::page(app, Said { key: "pipelines", title: words.title, note: words.page_note, action }, panel, |app, _| show_agent(app, None), content, cx)
}

fn request(app: &mut Snowkite) -> &mut TextEdit {
    &mut app.pipelines.request
}

fn examples() -> Vec<Example> {
    t().teams.describe.examples.iter().map(|one| Example { logo: Some(one.logo), words: one.words }).collect()
}

/// The words of the field that describes a pipeline: one to make, or a change to one.
pub(super) fn describe_words(new: bool) -> DescribeWords {
    let words = &t().teams.describe;
    DescribeWords { title: if new { words.make } else { words.title }, label: None, send: words.send, busy: words.busy, follow: words.follow, asking: words.asking, see: words.see }
}

fn asks(app: &Snowkite) -> El {
    row().w_full().child(mods::describe(app, "pipe-ask", describe_words(true), app.state.teams.writer(NEW), &app.pipelines.request, request, describe_new))
}

fn agent_request(app: &mut Snowkite) -> &mut TextEdit {
    &mut app.pipelines.agent_request
}

fn agent_examples() -> Vec<Example> {
    t().teams.agents.describe.examples.iter().map(|one| Example { logo: Some(one.logo), words: one.words }).collect()
}

fn asks_agent(app: &Snowkite) -> El {
    let words = &t().teams.agents.describe;
    let words = DescribeWords { title: words.title, label: None, send: words.send, busy: words.busy, follow: words.follow, asking: words.asking, see: words.see };
    row().w_full().child(mods::describe(app, "agent-ask", words, app.state.teams.writer(NEW_AGENT), &app.pipelines.agent_request, agent_request, describe_agent))
}

/// The pipelines, their runs or the agents, and what looks for one.
fn bar(app: &Snowkite, room: Room) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let page = &app.pipelines;
    let tabs = [Tab::Pipelines, Tab::Runs, Tab::Agents];
    let views = vec![Choice::new("missions", words.views.missions), Choice::new("runs", words.views.runs), Choice::new("agents", words.views.agents)];
    let views = segmented("pipes-view", words.title, views, tabs.iter().position(|tab| *tab == page.tab))
        .tabs()
        .on_choose(move |app: &mut Snowkite, at, _| switch_to(app, tabs[at]))
        .build(theme);
    let looks = if page.tab == Tab::Agents { words.page.search_agents } else { words.page.search };
    let field = || Field::new("pipe-search", looks, &page.query).search().placeholder(looks).on_edit(|app: &mut Snowkite| &mut app.pipelines.query).build(theme);
    let search = match page.tab {
        Tab::Runs => (!app.state.teams.pipelines().runs.is_empty()).then(|| runs::search(app)),
        _ => Some(field()),
    };
    let files = match page.tab {
        Tab::Runs => false,
        Tab::Pipelines => !pipelines(app).is_empty(),
        Tab::Agents => true,
    };
    let new = (files && js::trim(&page.query.text).is_empty()).then(|| filed::new_button(app)).flatten();
    if room.narrow() {
        return col().w_full().pt(20.0).pb(12.0).gap(8.0).child(row().w_full().items_center().justify_between().child(views).children(new)).children(search);
    }
    let search = search.map(|search| row().w(288.0).shrink().min_w(0.0).child(search));
    row().w_full().pt(28.0).pb(12.0).gap(8.0).items_center().child(views).child(el().grow(1.0)).children(search).children(new)
}

pub(super) fn quiet(said: &str, theme: &Theme) -> El {
    row().w_full().py(24.0).justify_center().role("status").label(said.to_owned()).child(text(said.to_owned()).font(sizes::BODY).color(theme.colors.text_muted).a11y_hidden())
}

/// The user's own, under their sections.
fn yours(app: &Snowkite, room: Room, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (page, words) = (&app.pipelines, &t().teams);
    if pipelines(app).is_empty() {
        return (!allowed(app, "saveTeam")).then(|| quiet(words.none_intro, &app.look.theme));
    }
    let wanted = js::trim(&page.query.text).to_lowercase();
    let says = |team: &Team| {
        let members = team.input.members.iter().map(|member| member.name.as_str());
        [team.input.name.as_str(), &team.input.note].into_iter().chain(members).collect::<Vec<_>>().join(" ").to_lowercase().contains(&wanted)
    };
    let shown: Vec<&str> = pipelines(app).iter().filter(|team| wanted.is_empty() || says(team)).map(|team| team.id.as_str()).collect();
    if shown.is_empty() {
        return Some(quiet(words.page.none_found, &app.look.theme));
    }
    let width = card_width(room);
    let cards = filed::cards(app, filed::Page::Pipelines, &shown, words.title, room.cards(), |id| {
        pipelines(app).iter().find(|team| team.id == id).map_or_else(el, |team| card(app, team, width, cx))
    });
    let list = col().key("pipe-list").w_full().gap(12.0).role("navigation").label(words.title).children(cards);
    Some(filed::area(app, "pipe-list", list, words.title))
}

fn card_width(room: Room) -> f32 {
    let columns = room.cards() as f32;
    (room.column() - TILES * (columns - 1.0)) / columns
}

/// The ground of a drawing: points, as under the canvas.
pub(super) fn ground(ink: Color) -> El {
    let points = canvas_with(move |[wide, high], _| {
        let along = |room: f32| (0..(room / DOTS).ceil() as u16).map(|at| DOTS / 2.0 + f32::from(at) * DOTS);
        along(high).flat_map(|y| along(wide).map(move |x| [x, y])).fold(Shape::new(), |shape, [x, y]| shape.rounded_rect([x - 0.75, y - 0.75, 1.5, 1.5], 0.75, ink))
    });
    points.absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden()
}

/// What a card `width` wide shows at its top.
fn drawing(key: &str, name: &str, plan: &Plan, width: f32, theme: &Theme, cx: &Cx<Snowkite>) -> El {
    let c = &theme.colors;
    let room = [width - 2.0 * (INSET + 1.0) - 24.0, FLOW - 8.0];
    let flow = live::live(key, name, plan, Fit { size: LiveSize::Mini, room }, &Acts::default(), theme, cx);
    row().w_full().h(FLOW).center().radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.canvas).child(ground(c.tint_3)).child(flow).inert().a11y_hidden()
}

/// A pipeline as it is: who works after whom.
fn card(app: &Snowkite, team: &Team, width: f32, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let key = format!("pipe-{}", team.id);
    let plan = plan_of(&team.input, app.state.teams.agents(), None);
    let flow = drawing(&format!("{key}-flow"), &team.input.name, &plan, width, theme, cx);
    let count = (t().teams.list.agents)(team.input.members.iter().filter(|member| member.script.is_none()).count() as f64);
    let said = col().grow(1.0).min_w(0.0);
    let said = said.child(text(team.input.name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0)).color(c.text).truncate());
    let said = said.children((!team.input.note.is_empty()).then(|| text(team.input.note.clone()).font(sizes::SMALL).color(c.text_muted).truncate()));
    let about = row().w_full().h(56.0).px(10.0).pt(4.0).pb(2.0).gap(12.0).items_center().child(said);
    let about = about.child(text(count.clone()).font(sizes::SMALL).color(c.text_muted).nowrap().shrink_by(0.0)).a11y_hidden();
    let label = [team.input.name.as_str(), &team.input.note, &count].into_iter().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(", ");
    let id = team.id.clone();
    let more = (allowed(app, "launchTeam") || allowed(app, "saveTeam")).then(|| {
        let more = icon_button(format!("{key}-more"), t().session.detail.more, icons::more()).build(theme).fill(c.work);
        el().absolute(width - 42.0, 10.0).size(28.0, 28.0).group_opacity(0.01, 1.0).child(menu_under(format!("{key}-more"), more, move |app| actions(app, &id)))
    });
    let body = frames::block(theme).key(key.clone()).w_full().padding(INSET).hover_border(c.tint_4).hover_group().cursor(Cursor::Pointer).child(flow).child(about).children(more);
    let id = team.id.clone();
    let press = move |app: &mut Snowkite, tx: &mut Tx| if app.pipelines.tab == Tab::Runs { ask(app, &id, Asked::Launch, tx) } else { pick(app, Some(&id), tx) };
    let body = headless::Button::new(ring(body, theme)).label(label).on_press(press).build();
    let id = team.id.clone();
    context_menu(key, body, move |app| actions(app, &id))
}

/// Whole pipelines to start from: pressed, one is a draft on its canvas.
fn templates(app: &Snowkite, room: Room, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let kind = KINDS[app.pipelines.kind.min(KINDS.len() - 1)];
    let names = &words.page.categories;
    let choices = KINDS.iter().map(|kind| Choice::new(*kind, names.get(kind).unwrap_or(kind))).collect();
    let choices = segmented("pipe-kinds", words.page.start, choices, Some(app.pipelines.kind)).on_choose(|app: &mut Snowkite, at, _| app.pipelines.kind = at).build(theme);
    let shown = words.templates.iter().filter(|template| kind == "all" || template.category == kind);
    let cards: Vec<El> = shown.map(|template| template_card(app, template.id, card_width(room), cx)).collect();
    let action = row().child(choices);
    col().w_full().pt(8.0).child(sheet::group_with(
        "pipe-start",
        Some(words.page.start),
        sheet::Around { action: Some(action), ..sheet::Around::default() },
        tiles(cards, room.cards()).w_full(),
        theme,
    ))
}

fn template_icon(id: &str) -> El {
    icons::mod_icon(match id {
        "ticket" => "ticket",
        "bugs" => "bug",
        "mockup" => "palette",
        "migration" => "layers",
        "security" => "shield",
        "release" => "rocket",
        "translation" => "globe",
        _ => "compass",
    })
}

fn template_card(app: &Snowkite, id: &'static str, width: f32, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let base = Base { cwd: String::new(), permission_mode: PermissionMode::Auto };
    let Some((template, team)) = words.templates.iter().find(|template| template.id == id).zip(team_of(id, base)) else { return el() };
    let mark = el().size(28.0, 28.0).shrink_by(0.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2);
    let mark = mark.child(icons::sized(template_icon(id), sizes::ICON_MD).color(c.text_secondary));
    let name = text(template.name).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().grow(1.0).min_w(0.0);
    let count = (words.list.agents)(team.members.len() as f64);
    let count = if template.needs.is_empty() { count } else { format!("{count}, {}", (words.page.needs)(template.needs)) };
    let count = text(count).font(sizes::SMALL).color(c.text_muted).nowrap().shrink_by(0.0);
    let about = text(template.about).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_muted).wrap().w_full();
    let said = col().w_full().px(8.0).pt(12.0).pb(10.0).gap(8.0).child(row().w_full().gap(10.0).items_center().child(mark).child(name).child(count)).child(about);
    let key = format!("pipe-template-{id}");
    let flow = drawing(&format!("{key}-flow"), template.name, &plan_of(&team, &[], None), width, theme, cx);
    let card = frames::block(theme).key(key).w_full().h_full().padding(INSET).hover_border(c.tint_4).cursor(Cursor::Pointer).child(flow).child(said.a11y_hidden());
    let press = move |app: &mut Snowkite, tx: &mut Tx| start_from(app, id, tx);
    headless::Button::new(ring(card, theme)).label(format!("{}, {}", template.name, template.about)).on_press(press).build()
}

/// The menu of a row.
fn actions(app: &Snowkite, id: &str) -> MenuItems {
    let words = &t().teams;
    let Some(team) = pipelines(app).iter().find(|team| team.id == id) else { return MenuItems::new(words.title) };
    let mut menu = MenuItems::new(team.input.name.clone());
    if allowed(app, "launchTeam") {
        let id = id.to_owned();
        menu = menu.item(Item::new(words.pipes.launch).key("launch").icon(icons::play()).on_select(move |app: &mut Snowkite, tx| ask(app, &id, Asked::Launch, tx)));
    }
    if allowed(app, "saveTeam") {
        let (id, input) = (id.to_owned(), team.input.clone());
        menu = menu.item(Item::new(words.pipes.duplicate).key("duplicate").icon(icons::duplicate()).on_select(move |app: &mut Snowkite, tx| duplicate(app, &input, tx)));
        menu = filed::filing(menu, app, &id);
        menu = menu.item(Item::new(words.remove).key("remove").icon(icons::remove()).danger(true).on_select(move |app: &mut Snowkite, tx| ask(app, &id, Asked::Remove, tx)));
    } else {
        menu = filed::filing(menu, app, id);
    }
    menu
}

/// The agents of the library under the sections of the user, his own first, and more to take.
fn agent_tiles(app: &Snowkite, room: Room) -> Vec<El> {
    let theme = &app.look.theme;
    let words = &t().teams;
    let wanted = js::trim(&app.pipelines.query.text).to_lowercase();
    let says = |agent: &&LibraryAgent| wanted.is_empty() || format!("{} {}", agent.agent.name, agent.agent.role).to_lowercase().contains(&wanted);
    let (provided, own): (Vec<_>, Vec<_>) = app.state.teams.agents().iter().filter(says).partition(|agent| agent.preset);
    let shown: Vec<&LibraryAgent> = own.into_iter().chain(provided).collect();
    if shown.is_empty() && !wanted.is_empty() {
        return vec![quiet(words.page.no_agent_found, theme)];
    }
    let ids: Vec<&str> = shown.iter().map(|agent| agent.agent.id.as_str()).collect();
    let filed = filed::cards(app, filed::Page::Agents, &ids, words.agents.title, room.cards(), |id| {
        shown.iter().find(|agent| agent.agent.id == id).map_or_else(el, |agent| agent_tile(app, agent))
    });
    let list = col().key("agent-list").w_full().gap(12.0).role("navigation").label(words.agents.title).children(filed);
    let list = filed::area(app, "agent-list", list, words.agents.title);
    let ready = (wanted.is_empty() && allowed(app, "saveTeam")).then(|| {
        let cards = tiles(words.agents.templates.iter().map(|each| ready_agent(each.id, theme)).collect(), room.cards()).w_full();
        sheet::group_with("agents-ready", Some(words.agents.ready), sheet::Around::default(), cards, theme)
    });
    std::iter::once(list).chain(ready).collect()
}

/// An agent to take: pressed, it is shown to be reviewed.
fn ready_agent(id: &'static str, theme: &Theme) -> El {
    let c = &theme.colors;
    let Some(one) = t().teams.agents.templates.iter().find(|each| each.id == id) else { return el() };
    let face = session_face(&format!("agent-ready-{id}-face"), one.name, &[one.role], MarkSize::Lg, false, None, theme);
    let said = col().grow(1.0).min_w(0.0).child(text(one.name).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0)).color(c.text).truncate());
    let said = said.child(text(one.role).font(sizes::SMALL).color(c.text_muted).truncate());
    let about = text(one.about).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_muted).wrap().w_full();
    let card = frames::block(theme).key(format!("agent-ready-{id}")).w_full().h_full().padding(14.0).gap(10.0).hover_border(c.tint_4).cursor(Cursor::Pointer);
    let card = card.child(row().w_full().gap(12.0).items_center().child(face).child(said).a11y_hidden()).child(about.a11y_hidden());
    let agent = Agent { name: one.name.to_owned(), role: one.role.to_owned(), prompt: one.prompt.to_owned(), ..Agent::default() };
    headless::Button::new(ring(card, theme)).label(format!("{}, {}", one.name, one.about)).on_press(move |app: &mut Snowkite, _: &mut Tx| agents::propose(app, &agent)).build()
}

fn agent_tile(app: &Snowkite, agent: &LibraryAgent) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (id, name) = (agent.agent.id.clone(), agent.agent.name.clone());
    let key = format!("agent-{id}");
    let on = app.pipelines.agent.as_ref() == Some(&id);
    let note = if agent.agent.role != name {
        agent.agent.role.clone()
    } else if agent.modified {
        t().teams.agents.modified.to_owned()
    } else if agent.preset {
        t().teams.agents.provided.to_owned()
    } else {
        String::new()
    };
    let face = session_face(&format!("{key}-face"), &name, &[&agent.agent.role], MarkSize::Lg, false, None, theme);
    let said = col().grow(1.0).min_w(0.0).child(text(name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate());
    let said = said.children((!note.is_empty()).then(|| text(note).font(sizes::SMALL).color(c.text_muted).truncate()));
    let badge = (!agent.agent.model.is_empty()).then(|| graph::model_badge(&agent.agent.model, false, theme));
    let files = |id: &str| {
        let id = id.to_owned();
        move |app: &Snowkite| filed::filing(MenuItems::new(t().teams.agents.title), app, &id)
    };
    let more = filed::edits(app).then(|| {
        let more = icon_button(format!("{key}-more"), t().session.detail.more, icons::more()).build(theme);
        row().shrink_by(0.0).group_opacity(0.01, 1.0).child(menu_under(format!("{key}-more"), more, files(&id)))
    });
    let inside = [face.a11y_hidden(), said.a11y_hidden()].into_iter().chain(badge.map(El::a11y_hidden)).chain(more);
    let menu = files(&id);
    let opens = el().key(key.clone()).absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_LG).cursor(Cursor::Pointer);
    let shown = id.clone();
    let opens = headless::Button::new(ring(opens, theme)).label(name).on_press(move |app: &mut Snowkite, _: &mut Tx| show_agent(app, Some(shown.clone()))).build();
    let opens = filed::cover(app, opens, &id);
    context_menu(key, frames::tile(on, opens, inside, theme).hover_group(), menu)
}
