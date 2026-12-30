//! The page: the pipelines or the agents on its left, what is picked on its right.

use rune::{Color, Current, Cursor, Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::{format, media};
use snowkite_core::protocol::{LibraryAgent, Team, TeamRun};
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::runs::live_counts;
use snowkite_core::words::t;

use super::{Asked, NEW, add_agent, allowed, ask, current, detail, duplicate, pick, pipelines, switch_to};
use crate::icons::marks::MarkSize;
use crate::kit::{Button, Tone, frames, shown};
use crate::screens::accounts::agents;
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::screens::shared::filed;
use crate::screens::shared::marks::{session_face, team_face};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons};

/// Of the list, and of the panel beside the canvas.
pub(super) const SIDE: f32 = 268.0;

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = &app.pipelines;
    let words = &t().teams;
    let small = !media::is_wide(cx.window_width());
    let opened = if page.agents { page.agent.is_some() } else { page.shown.is_some() };
    let body = row().key("pipelines").w_full().h_full().min_h(0.0).gap(sizes::GAP).role("region").label(if page.agents { words.agents.title } else { words.title });
    let body = body.children((!small || !opened).then(|| side(app, small, cx)));
    body.children((!small || opened).then(|| col().key("pipe-main").grow(1.0).min_w(0.0).h_full().child(main(app, small, cx))))
}

fn main(app: &Snowkite, small: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    if app.pipelines.agents {
        let there = |id: &&String| app.state.teams.agents().iter().any(|each| each.agent.id == **id);
        return match app.pipelines.agent.as_ref().filter(there) {
            Some(id) => agents::library(app, id, cx),
            None => frames::pane(app, "pipe-main").h_full().items_center().py(sizes::SPACE_6).child(text(words.agents.none).font(sizes::BODY).color(theme.colors.text_muted)),
        };
    }
    match current(app).and_then(|id| app.pipelines.details.get(&id)) {
        Some(one) => detail::draw(app, one, small, cx),
        None => none(app),
    }
}

/// No pipeline yet.
fn none(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let icon = row().size(44.0, 44.0).center().radius(sizes::RADIUS_MD).fill(c.panel_raised).child(icons::sized(icons::pipeline(), sizes::ICON_LG).color(c.text_secondary));
    let first = allowed(app, "saveTeam").then(|| {
        let new = |app: &mut Snowkite, tx: &mut Tx| pick(app, Some(NEW), tx);
        Button::new("pipe-first", words.add).icon(icons::plus()).tone(Tone::Primary).on_press(new).build(theme)
    });
    let body = col()
        .w_full()
        .px(sizes::SPACE_5)
        .py(56.0)
        .gap(8.0)
        .items_center()
        .child(icon)
        .child(text(words.none).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text))
        .child(text(words.none_intro).font(sizes::BODY).color(c.text_muted).wrap().max_w(352.0).align(rune::Align::Center))
        .children(first);
    frames::pane(app, "pipe-main").h_full().child(body)
}

fn side(app: &Snowkite, small: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let page = &app.pipelines;
    let views = [("missions", words.views.missions, Some(icons::pipeline())), ("agents", words.views.agents, Some(icons::agent()))];
    let views = tabs("pipes-view", words.title, views, Some(usize::from(page.agents)), true, theme, |app: &mut Snowkite, at, _| switch_to(app, at == 1));
    let new = allowed(app, "saveTeam").then(|| {
        let (key, name) = if page.agents { ("pipe-new-agent", words.agents.add) } else { ("pipe-new", words.add) };
        let agents = page.agents;
        let press = move |app: &mut Snowkite, tx: &mut Tx| if agents { add_agent(app, tx) } else { pick(app, Some(NEW), tx) };
        new_button(key, name, !page.agents && page.shown.as_deref() == Some(NEW), c).on_press(press).build()
    });
    let rows = if page.agents { agent_rows(app) } else { rows(app, cx) };
    let name = if page.agents { words.agents.title } else { words.title };
    let list = col().key("pipe-list").w_full().grow(1.0).min_h(0.0).px(8.0).pb(8.0).gap(2.0).scroll(ScrollSpec::default()).role("navigation").label(name).children(rows);
    let list = if page.agents { list } else { filed::area(app, "pipe-list", list, name) };
    let frame = col().key("pipe-side-list").h_full().min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG);
    let frame = app.look.pane(frame, "pipe-side", theme.nav_fill());
    let frame = if small { frame.grow(1.0).min_w(0.0) } else { frame.w(SIDE) };
    let views = row().w_full().pt(8.0).px(8.0).pb(6.0).child(views);
    frame.border(1.0, c.border).child(views).children(new.map(|new| row().w_full().px(8.0).pb(6.0).child(new))).child(list)
}

/// A segmented choice as wide as its column, which the shared one never is; `even`: each as wide as the others.
pub(super) fn tabs<const N: usize>(
    key: &str,
    name: &str,
    choices: [(&str, &str, Option<El>); N],
    chosen: Option<usize>,
    even: bool,
    theme: &Theme,
    choose: impl Fn(&mut Snowkite, usize, &mut Tx) + 'static,
) -> El {
    let c = &theme.colors;
    let mut control = headless::Segmented::new(key).label(name).selected_opt(chosen).wrap(true).on_select_tx(move |app: &mut Snowkite, at, _: &str, tx| choose(app, at, tx));
    for (at, (id, words, icon)) in choices.into_iter().enumerate() {
        let on = chosen == Some(at);
        let ink = if on { c.text } else { c.text_muted };
        let body = row().h(sizes::HEIGHT_SMALL).px(6.0).gap(6.0).center().radius(sizes::RADIUS_SM).grow(1.0).hover_group().cursor(Cursor::Pointer);
        let body = if even { body.w(0.0).min_w(0.0) } else { body };
        let body = if on { body.fill(c.tint_2) } else { body };
        let body = body.children(icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(ink).group_color(c.text)));
        let said = text(words.to_owned()).font(sizes::LABEL).color(ink).group_color(c.text).a11y_hidden();
        let body = body.child(if even { said.truncate().shrink() } else { said });
        control = control.item(headless::SegmentedItem::new(id, words).visual(body.key(format!("{key}-{id}")).focus_ring(2.0, -2.0, c.focus)));
    }
    control.container(row().key(key.to_owned()).w_full().padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2)).build()
}

/// The button that makes one, at the head of a list: its cross is on the accent.
fn new_button(key: &str, name: &str, on: bool, c: &Colors) -> headless::Button {
    let cross = row().size(16.0, 16.0).center().radius(sizes::RADIUS_XS).fill(c.accent).child(icons::sized(icons::plus(), 10.0).color(c.accent_text));
    let ink = if on { c.text } else { c.text_secondary };
    let body = row()
        .key(key.to_owned())
        .w_full()
        .h(sizes::HEIGHT_LARGE)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .border(1.0, c.border)
        .hover_fill(c.panel_raised)
        .focus_ring(2.0, -2.0, c.focus);
    let body = if on { body.fill(c.panel_raised) } else { body };
    let body = body.child(cross).child(text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(ink).a11y_hidden());
    headless::Button::new(body).label(name.to_owned()).pressed(on)
}

/// A row of either list, lit when it is the one shown.
fn line(key: String, on: bool, c: &Colors) -> El {
    let line = col().key(key).w_full().px(10.0).py(8.0).gap(4.0).radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    if on { line.fill(c.tint_2).current(Current::Page) } else { line.hover_fill(c.tint_1) }
}

fn rows(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Vec<El> {
    let runs = &app.state.teams.pipelines().runs;
    let shown = current(app);
    let ids: Vec<&str> = pipelines(app).iter().map(|team| team.id.as_str()).collect();
    filed::draw(app, &ids, t().teams.title, "group", |id| {
        let Some(team) = pipelines(app).iter().find(|team| team.id == id) else { return el() };
        let last = runs.iter().filter(|run| run.team_id == team.id).max_by(|a, b| a.at.total_cmp(&b.at));
        pipeline_row(app, team, last, shown.as_deref() == Some(id), cx)
    })
}

fn pipeline_row(app: &Snowkite, team: &Team, last: Option<&TeamRun>, on: bool, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let key = format!("pipe-{}", team.id);
    let counts = live_counts(&team.id, &app.state.teams.pipelines().runs, app.state.sessions(), app.state.store.seen());
    let live = (counts.live > 0).then_some(match (counts.failed, counts.asking) {
        (0, 0) => (words.pipes.live, c.working, c.working_soft),
        (0, _) => (words.pipes.live, c.permission, c.permission_soft),
        _ => (words.pipes.failed, c.error, c.error_soft),
    });
    let ago = last.map(|run| (app.pipelines.now - run.at) as i64);
    let ink = if on { c.text } else { c.text_secondary };
    let name = shown::scrolling_name(&format!("{key}-name"), &team.input.name, sizes::STRONG, ink, app.pipelines.hovered.as_ref() == Some(&team.id), cx);
    let time = ago.map(|ago| text(format::age(&Words, ago)).font(sizes::SMALL).color(c.text_muted).help(format::ago(&Words, ago)));
    let title = row().w_full().gap(8.0).items_center().child(row().shrink().min_w(0.0).child(name));
    let title = title.children(live.map(|(words, tone, soft)| badge(words, tone, soft))).child(el().grow(1.0)).children(time);
    let note = (!team.input.note.is_empty()).then(|| text(team.input.note.clone()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap().max_lines(2).w_full());
    let agents = (words.list.agents)(team.input.members.iter().filter(|member| member.script.is_none()).count() as f64);
    let meta = row().w_full().pt(4.0).gap(8.0).items_center().child(heads(app, team, &key));
    let meta = meta.child(text(agents.clone()).font(sizes::SMALL).color(c.text_muted).truncate().shrink());
    let said = [Some(team.input.name.clone()), live.map(|(words, ..)| words.to_owned()), ago.map(|ago| format::ago(&Words, ago)), Some(team.input.note.clone()), Some(agents)];
    let said = said.into_iter().flatten().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(", ");
    let body = line(key.clone(), on, c).child(title.a11y_hidden()).children(note.map(El::a11y_hidden)).child(meta.a11y_hidden());
    let id = team.id.clone();
    let body = headless::Button::new(body).label(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, Some(&id), tx)).build();
    let id = team.id.clone();
    let body = body.on_hover_change(move |app: &mut Snowkite, over: bool, _: &mut Tx| {
        if over {
            app.pipelines.hovered = Some(id.clone());
        } else if app.pipelines.hovered.as_ref() == Some(&id) {
            app.pipelines.hovered = None;
        }
    });
    let id = team.id.clone();
    context_menu(key, body, move |app| actions(app, &id))
}

fn heads(app: &Snowkite, team: &Team, key: &str) -> El {
    let people = std::iter::once((&team.input.lead.name, None)).chain(team.input.members.iter().map(|member| (&member.name, member.agent.as_deref())));
    let face = |(name, agent): (&String, Option<&str>)| {
        team_face(&format!("{key}-face-{name}"), name, &team.input.members, app.state.teams.agents(), agent, MarkSize::Sm, None, &app.look.theme)
    };
    row().gap(2.0).items_center().children(people.filter(|(name, _)| !name.is_empty()).take(6).map(face))
}

fn badge(words: &str, tone: Color, soft: Color) -> El {
    let dot = el().size(5.0, 5.0).radius(2.5).fill(tone);
    let body = row().h(sizes::HEIGHT_TAG).px(6.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).fill(soft).child(dot);
    body.child(text(words.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM)).color(tone))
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
        menu = with_filing(menu, app, &id);
        menu = menu.item(Item::new(words.remove).key("remove").icon(icons::remove()).danger(true).on_select(move |app: &mut Snowkite, tx| ask(app, &id, Asked::Remove, tx)));
    } else {
        menu = with_filing(menu, app, id);
    }
    menu
}

fn with_filing(menu: MenuItems, app: &Snowkite, id: &str) -> MenuItems {
    match filed::menu_item(app, id) {
        Some(item) => menu.item(item),
        None => menu,
    }
}

/// The agents of the library: those provided, then the user's own.
fn agent_rows(app: &Snowkite) -> Vec<El> {
    let c = &app.look.theme.colors;
    let words = &t().teams;
    let (provided, own): (Vec<_>, Vec<_>) = app.state.teams.agents().iter().partition(|agent| agent.preset);
    let title = |words: &str| row().px(10.0).pt(8.0).pb(4.0).child(text(words.to_owned()).font(sizes::LABEL).color(c.text_muted));
    let mut rows = vec![title(words.pipes.add.provided)];
    rows.extend(provided.into_iter().map(|agent| agent_row(app, agent)));
    if !own.is_empty() {
        rows.push(title(words.agents.mine));
    }
    rows.extend(own.into_iter().map(|agent| agent_row(app, agent)));
    rows
}

fn agent_row(app: &Snowkite, agent: &LibraryAgent) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (id, name) = (agent.agent.id.clone(), agent.agent.name.clone());
    let key = format!("agent-{id}");
    let on = app.pipelines.agent.as_ref() == Some(&id);
    let face = session_face(&format!("{key}-face"), &name, &[&agent.agent.role], MarkSize::Md, false, None, theme);
    let edited = agent.modified.then(|| el().size(6.0, 6.0).radius(3.0).fill(c.accent).help(t().teams.agents.modified));
    let words = text(name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().grow(1.0).min_w(0.0);
    let body = line(key, on, c).child(row().w_full().gap(8.0).items_center().child(face).child(words).children(edited).a11y_hidden());
    headless::Button::new(body).label(name).on_press(move |app: &mut Snowkite, _: &mut Tx| app.pipelines.agent = Some(id.clone())).build()
}

/// The dot of a state.
pub(super) fn dot(tone: Color) -> El {
    el().size(7.0, 7.0).radius(3.5).fill(tone)
}
