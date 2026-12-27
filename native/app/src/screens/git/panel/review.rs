//! The step "review": another agent, or this session, looks at the changes before the team does.

use rune::{Cursor, El, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{GitAction, GitRange, GitRepo, ReviewPoint, WorkerSignIn};
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::state::git::{OpenFile, Source};
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::words::t;

use super::changes::from;
use super::parts::{Choice, MainAction, foot, quiet, say_failure, toast_failure};
use super::{On, act};
use crate::Snowkite;
use crate::kit::Button;
use crate::theme::sizes;

/// The agents that can review for this session: signed in, on, and not the one that wrote. Each with its name.
fn reviewers(app: &Snowkite, id: &str) -> Vec<(String, String)> {
    let Some(session) = super::find(app, id) else { return vec![] };
    let store = &app.state.store;
    let home = store.home(session.machine.as_deref());
    let Some(preferences) = home.preferences.as_deref().or(store.preferences()) else { return vec![] };
    let ready = |cli: &String| home.worker_status.get(cli) == Some(&WorkerSignIn::Ready) && session.provider.as_ref() != Some(cli) && agent_on(cli, preferences);
    agent_clis(preferences.agents.as_deref().unwrap_or_default())
        .into_iter()
        .filter(ready)
        .map(|cli| {
            let name = agent_name(&cli, Some(preferences));
            (cli, name)
        })
        .collect()
}

/// One at a time: the end of the last is waited for.
fn run(app: &mut Snowkite, id: &str, action: GitAction, tx: &mut Tx) {
    if !app.git_panel.reviews.insert(id.to_owned()) {
        return;
    }
    let whose = id.to_owned();
    act(app, id, action, tx, move |app, outcome, tx| {
        app.git_panel.reviews.remove(&whose);
        toast_failure(app, &outcome, tx);
    });
}

/// By another agent, or by this session (none).
fn asks(id: &str, by: Option<String>) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let id = id.to_owned();
    move |app: &mut Snowkite, tx: &mut Tx| run(app, &id, GitAction::Review { by: by.clone() }, tx)
}

pub(super) fn view(app: &Snowkite, on: &On, repo: &GitRepo) -> El {
    let theme = &app.look.theme;
    let words = &t().git.review;
    let id = &on.session.id;
    let state = on.state;
    let resting = !state.reviewing && !state.fixing;
    let idle = resting && on.flow.step == snowkite_core::state::git::steps::Step::Review;
    if idle && on.can_act {
        let act_on = |action: fn(String) -> GitAction| {
            let (id, root) = (id.clone(), repo.root.clone());
            move |app: &mut Snowkite, tx: &mut Tx| run(app, &id, action(root.clone()), tx)
        };
        let pass = act_on(|root| GitAction::PassReview { root });
        let busy = app.git_panel.reviews.contains(id);
        let main = if state.points.is_empty() {
            let ready = reviewers(app, id);
            let first = ready.first();
            let main = MainAction::new(words.ask, asks(id, first.map(|(cli, _)| cli.clone()))).left(words.pass, pass).note(first.map(|(_, name)| (words.by)(name))).busy(busy);
            if first.is_none() || busy {
                main
            } else {
                let whose = id.clone();
                main.choices(id, move |app| {
                    let others = reviewers(app, &whose).into_iter().skip(1).map(|(cli, name)| Choice::new((words.by)(&name), asks(&whose, Some(cli))));
                    others.chain([Choice::new(words.self_, asks(&whose, None))]).collect()
                })
            }
        } else {
            let fix = act_on(|root| GitAction::FixPoints { root });
            MainAction::new((words.fix)(state.points.len() as f64), fix).left(words.leave, pass).busy(busy)
        };
        foot(app, [main.build(app)]);
    }
    if !state.points.is_empty() {
        return col().w_full().role("list").children(state.points.iter().map(|each| point(app, id, repo, each, idle && on.can_act)).collect::<Vec<_>>());
    }
    if !resting {
        return col().w_full();
    }
    let said = match &repo.reviewed {
        Some(snowkite_core::protocol::ReviewEnd::Clean) => words.clean,
        Some(snowkite_core::protocol::ReviewEnd::Fixed) => words.fixed,
        Some(snowkite_core::protocol::ReviewEnd::Skipped) => words.skipped,
        _ => words.title,
    };
    quiet(said, theme).wrap().w_full()
}

/// Something found: pressed, it opens the line it is on.
fn point(app: &Snowkite, id: &str, repo: &GitRepo, point: &ReviewPoint, idle: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.work;
    let open = point.root.clone().filter(|root| !root.is_empty() && !point.path.is_empty());
    let look = row().key(format!("git-point-{}", point.id)).w_full().focus_ring(2.0, 2.0, c.focus);
    let title = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * 1.4);
    let look = look.child(text(point.text.clone()).font(title).color(c.text).wrap().wrap_anywhere().w_full().a11y_hidden());
    let title = headless::Button::new(if open.is_some() { look.cursor(Cursor::Pointer) } else { look }).label(point.text.clone()).disabled(open.is_none());
    let whose = id.to_owned();
    let source = Source::Range(GitRange::Branch);
    let file = OpenFile { root: open.unwrap_or_else(|| repo.root.clone()), path: point.path.clone(), source, line: point.line.filter(|line| *line > 0) };
    let title = title.on_press(move |app: &mut Snowkite, _: &mut Tx| app.state.git.open_file(&whose, Some(file.clone()))).build();
    let place = (!point.path.is_empty()).then(|| from(&point.path, point.line, app));
    let all = row().w_full().py(sizes::SPACE_2).gap(10.0).items_start().role("listitem").child(col().grow(1.0).min_w(0.0).gap(3.0).child(title).children(place));
    all.children(idle.then(|| {
        let (id, seen) = (id.to_owned(), point.id.clone());
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            // it goes from the list when the server says so
            act(app, &id, GitAction::Seen { point: seen.clone() }, tx, say_failure);
        };
        Button::new(format!("git-seen-{}", point.id), words.seen).small().help(words.seen_title).on_press(press).build(theme)
    }))
}
