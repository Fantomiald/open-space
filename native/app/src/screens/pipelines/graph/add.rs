//! What to add to the pipeline: a wait on a link, an agent of the library, a one-off agent, a script (`AddPanel` of
//! `TeamFlow.tsx`).

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{El, Tx, col, el, text};
use snowkite_core::protocol::{ClientMessage, LibraryAgent, TeamInput, TeamMember};
use snowkite_core::rules::js;
use snowkite_core::state::teams::agents::{blank_agent, free_agent_name};
use snowkite_core::state::teams::edit;
use snowkite_core::state::teams::graph::START;
use snowkite_core::words::t;

use super::board::{Did, PAUSE};
use super::cards::{model_badge, wait_icon, wait_tone};
use super::draft::AddAt;
use super::fields::Text;
use super::panel::{Panel, adds, wide_button};
use super::{did, draft, open};
use crate::icons::marks::MarkSize;
use crate::kit::Button;
use crate::kit::shown::kbd;
use crate::screens::shared::marks::session_face;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const WAITS: [&str; 4] = ["you", "pullRequest", "delay", "lead"];

/// The agents whose name or job says these words, those that come with Snowkite first.
fn found<'a>(agents: &'a [LibraryAgent], query: &str) -> Vec<&'a LibraryAgent> {
    let wanted = js::trim(query).to_lowercase();
    let says = |words: &str| words.to_lowercase().contains(&wanted);
    agents.iter().filter(|each| wanted.is_empty() || says(&each.agent.name) || says(&each.agent.role)).collect()
}

/// Adds the step this makes where it was asked, and opens it.
fn put(app: &mut Snowkite, id: &str, make: impl FnOnce(&TeamInput) -> TeamMember, tx: &mut Tx) {
    let Some(adding) = app.graph.boards.get(id).and_then(|board| board.ui.adding.clone()) else { return };
    let Some(team) = draft(app, id) else { return };
    let member = make(team);
    let (step, next) = (member.id.clone(), adding.put(team, member));
    did(app, id, Did::Added(Box::new(next), step), tx);
}

fn of_library(app: &mut Snowkite, id: &str, agent: &str, name: &str, tx: &mut Tx) {
    put(app, id, |team| TeamMember { agent: Some(agent.to_owned()), ..edit::new_member(team, &edit::free_name(team, name)) }, tx);
}

/// Numbers of `[0, 1)` no two of which are alike: for an id, not for a secret.
fn random() -> f64 {
    static SEED: LazyLock<AtomicU64> = LazyLock::new(|| AtomicU64::new(SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_nanos() as u64)));
    let mut mixed = SEED.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (mixed >> 11) as f64 / (1u64 << 53) as f64
}

/// A new agent of the library, put in the pipeline at once. Nothing while the server is away.
fn create(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let name = free_agent_name(app.state.teams.agents().iter().map(|each| each.agent.name.as_str()), t().teams.agents.new_name);
    let agent = blank_agent(&name, &mut random);
    let message = ClientMessage::SaveAgent { agent: agent.clone() };
    if app.act(tx, |desk| desk.send(&message)) {
        of_library(app, id, &agent.id, &agent.name, tx);
    }
}

pub fn panel(panel: &Panel, adding: &AddAt) -> El {
    let c = &panel.theme().colors;
    let (words, own) = (&t().teams.flow, &t().teams.pipes.add);
    let name = |id: &str| if id == START { words.start.to_owned() } else { panel.team.members.iter().find(|each| each.id == id).map(|each| each.name.clone()).unwrap_or_default() };
    let place = match (adding.from.as_deref(), adding.to.as_deref()) {
        _ if adding.beside.is_some() => (own.beside)(&name(adding.beside.as_deref().unwrap_or_default())),
        (Some(from), Some(to)) => (own.between)(&name(from), &name(to)),
        (Some(from), None) if from != START => (own.after)(&name(from)),
        _ => own.anywhere.to_owned(),
    };
    let mark =
        el().size(32.0, 32.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(icons::sized(icons::crew(), 16.0).color(c.text_secondary)).a11y_hidden();
    let head = panel.head(mark, own.title, Some(&place), vec![]);

    let agents = panel.app.state.teams.agents();
    let query = panel.board.ui.texts.get(&Text::Search).map(|typing| typing.edit.text.clone()).unwrap_or_default();
    let wanted = !js::trim(&query).is_empty();
    let shown = found(agents, &query);
    let first = shown.first().map(|agent| (agent.agent.id.clone(), agent.agent.name.clone()));
    let id = panel.id();
    let enter = first.clone();
    let search = panel.text("", Text::Search, own.search, |field| {
        field.placeholder(own.search).search().on_submit(move |app: &mut Snowkite, tx| {
            if let Some((agent, name)) = &enter {
                of_library(app, &id, agent, name, tx);
            }
        })
    });
    let group = |words: &str| text(words.to_owned()).font(sizes::LABEL).color(c.text_muted).px(8.0).pt(8.0).pb(4.0);
    let mut rows = vec![search];
    let target = adding.to.as_deref().and_then(|to| panel.team.members.iter().find(|each| each.id == to));
    if let Some(target) = target.filter(|target| target.wait.is_none() && !wanted) {
        rows.push(group(words.wait_title));
        for kind in WAITS {
            let (id, step) = (panel.id(), target.id.clone());
            let mark = icons::sized(wait_icon(kind), 20.0).color(wait_tone(kind, c));
            rows.push(adds(panel, &format!("wait-{kind}"), mark, words.wait_kinds.get(kind).unwrap_or(kind), words.wait_hints.get(kind), vec![], move |app, tx| {
                let Some(team) = draft(app, &id).map(|team| edit::with_wait(team, &step, Some(edit::new_wait(team, &step, kind)))) else { return };
                super::change(app, &id, team, None, tx);
                open(app, &id, Some(format!("{PAUSE}{step}")));
            }));
        }
    }
    for (title, preset) in [(own.provided, true), (own.mine, false)] {
        let some: Vec<&&LibraryAgent> = shown.iter().filter(|agent| agent.preset == preset).collect();
        if !some.is_empty() {
            rows.push(group(title));
        }
        for agent in some {
            let agent = &agent.agent;
            let mut after = vec![model_badge(&agent.model, false, panel.theme())];
            if first.as_ref().is_some_and(|(id, _)| *id == agent.id) {
                after.push(kbd("↵", false, panel.theme()));
            }
            let mark = session_face(&format!("pick-face-{}", agent.id), &agent.name, &[&agent.role], MarkSize::Md, false, None, panel.theme());
            let (id, of, name) = (panel.id(), agent.id.clone(), agent.name.clone());
            rows.push(adds(panel, &format!("pick-{}", agent.id), mark, &agent.name, None, after, move |app, tx| of_library(app, &id, &of, &name, tx)));
        }
    }
    let plain = |icon: El| el().size(28.0, 20.0).center().child(icons::sized(icon, 16.0).color(c.text_muted));
    if !wanted {
        let id = panel.id();
        rows.push(adds(panel, "one-off", plain(icons::plus()), words.no_agent, Some(words.no_agent_hint), vec![], move |app, tx| {
            put(app, &id, |team| edit::new_member(team, &edit::free_name(team, &(t().teams.new_agent)((team.members.len() + 1) as f64))), tx);
        }));
        let id = panel.id();
        rows.push(adds(panel, "script", plain(icons::terminal()), words.script, Some(words.script_hint), vec![], move |app, tx| {
            put(app, &id, |team| edit::new_script_step(team, &edit::free_name(team, t().teams.flow.script)), tx);
        }));
    }
    let id = panel.id();
    let make = Button::new(format!("create-agent-{id}"), own.create).icon(icons::plus()).on_press(move |app: &mut Snowkite, tx: &mut Tx| create(app, &id, tx));
    rows.push(el().w_full().pt(12.0).child(wide_button(make, panel.theme())));
    panel.scrolled(head, None, vec![col().role("menu").label(words.pick).w_full().gap(2.0).children(rows)])
}

#[cfg(test)]
mod tests {
    use super::random;

    #[test]
    fn two_new_agents_never_share_an_id() {
        let ids: std::collections::BTreeSet<String> = (0..1000).map(|_| snowkite_core::state::teams::agents::new_agent_id(&mut random)).collect();
        assert_eq!(ids.len(), 1000);
        assert!(ids.iter().all(|id| id.len() == 12));
    }
}
