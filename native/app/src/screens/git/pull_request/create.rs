//! Opening a pull request, once GitHub is connected.

use rune::{Cx, El, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::{ClientMessage, Forge, ForgeStatus, GitAction, GitRepo, Preferences, Session, SuggestFor};
use snowkite_core::rules::js;
use snowkite_core::state::git::places::Tone;
use snowkite_core::words::t;

use super::{end, field, find, is_busy, is_set, sent, set, start, written};
use crate::kit::shown::{copy_button, copyable};
use crate::kit::{Button, Tone as Kind, icon_button, switch};
use crate::screens::git::panel::act;
use crate::screens::git::panel::parts::{MainAction, foot, notice, quiet, toast_failure};
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const TITLE: usize = 256;

/// The drafts of its title and of its text.
fn drafts(root: &str) -> [String; 2] {
    [format!("create {root} title"), format!("create {root} body")]
}

/// Whether it will be opened as a draft: as chosen for this one, else as the settings say.
fn as_draft(app: &Snowkite, root: &str) -> bool {
    let first = app.state.store.preferences().and_then(|preferences| preferences.git_draft).unwrap_or(false);
    is_set(app, &format!("create {root} draft"), first)
}

fn repo_at<'a>(app: &'a Snowkite, id: &str, root: &str) -> Option<&'a GitRepo> {
    app.state.git.state(id)?.repos.iter().find(|repo| repo.root == root)
}

/// The title until one is written: that of the only commit, else of the session.
fn first_title(session: &Session, repo: &GitRepo) -> String {
    match &repo.commits[..] {
        [only] => only.subject.clone(),
        commits => session.title.clone().or(commits.last().map(|commit| commit.subject.clone())).unwrap_or_default(),
    }
}

/// Its title and its text, as they would leave.
fn words_of(app: &Snowkite, id: &str, root: &str) -> Option<[String; 2]> {
    let first = first_title(find(app, id)?, repo_at(app, id, root)?);
    let [title, body] = drafts(root);
    Some([written(app, &title, &first), written(app, &body, "")])
}

/// Has its words written. Those typed meanwhile are not written over.
fn write(app: &mut Snowkite, id: &str, root: &str, tx: &mut Tx) {
    let Some(before) = words_of(app, id, root) else { return };
    if !start(app, id, root, "write") {
        return;
    }
    let (whose, of) = (id.to_owned(), root.to_owned());
    act(app, id, GitAction::Suggest { root: root.to_owned(), files: vec![], r#for: SuggestFor::PullRequest }, tx, move |app, outcome, tx| {
        end(app, &whose, &of, "write");
        if !toast_failure(app, &outcome, tx) {
            return;
        }
        let now = words_of(app, &whose, &of).unwrap_or_default();
        let given = [outcome.title, outcome.text];
        for (((draft, given), before), now) in drafts(&of).iter().zip(given).zip(before).zip(now) {
            if let Some(given) = given.filter(|given| !given.is_empty() && before == now) {
                app.state.git.draft(draft, Some(&given));
            }
        }
    });
}

fn open(app: &mut Snowkite, id: &str, root: &str, tx: &mut Tx) {
    let Some([title, body]) = words_of(app, id, root) else { return };
    if js::trim(&title).is_empty() || !start(app, id, root, "open") {
        return;
    }
    let of = (id.to_owned(), root.to_owned());
    app.pull_request.failures.remove(&of);
    let draft = as_draft(app, root);
    let action = GitAction::Open { root: root.to_owned(), title: js::trim(&title).to_owned(), body: body.clone(), draft };
    act(app, id, action, tx, move |app, outcome, _| {
        end(app, &of.0, &of.1, "open");
        if !outcome.ok {
            app.pull_request.failures.insert(of, outcome);
            return;
        }
        let [of_title, of_body] = drafts(&of.1);
        sent(app, &of_title, "", &title);
        sent(app, &of_body, "", &body);
        app.pull_request.set.remove(&format!("create {} draft", of.1));
    });
}

/// The forge is off, its command is missing, or nobody is signed in.
fn connect(app: &Snowkite, forge: &Forge, on: bool, status: Option<&ForgeStatus>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.connect;
    let gitlab = *forge == Forge::Gitlab;
    let (title, about, missing, turn_on) =
        if gitlab { (words.gitlab.title, words.gitlab.text, words.gitlab.missing, words.gitlab.on) } else { (words.title, words.text, words.missing, words.on) };
    let install = match (gitlab, cfg!(windows)) {
        (true, true) => "winget install --id GLab.GLab",
        (true, false) => "brew install glab",
        (false, true) => "winget install --id GitHub.cli",
        (false, false) => "brew install gh",
    };
    let id = forge.as_str().to_owned();
    let checked = status.is_some();
    let found = status.is_some_and(|status| status.version.is_some());
    let step = |said: &str, command: &str| {
        let copy = copy_button("pr-copy", command, &app.pull_request.copied, |app: &mut Snowkite| &mut app.pull_request.copied);
        col().w_full().gap(sizes::SPACE_1).child(text(said.to_owned()).font(sizes::BODY).color(c.text_secondary).wrap().w_full()).child(copyable(command, false, copy, theme))
    };
    let step =
        if checked && !found { Some(step(missing, install)) } else { (on && checked).then(|| step(words.sign_in, if gitlab { "glab auth login" } else { "gh auth login" })) };
    let button = if !on && (found || !checked) {
        Button::new("pr-connect", turn_on).tone(Kind::Primary).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            let mut forges = app.state.store.preferences().and_then(|all| all.forges.clone()).unwrap_or_default();
            forges.insert(id.clone(), true);
            let preferences = Box::new(Preferences { forges: Some(forges), ..Preferences::default() });
            app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
        })
    } else {
        let button = Button::new("pr-recheck", if checked { words.recheck } else { words.checking }).disabled(!checked);
        button.icon(if checked { icons::refresh() } else { icons::starting() }).on_press(|app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::Forges));
        })
    };
    let title = text(title).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text);
    let said = text(about).font(sizes::BODY).color(c.text_muted).wrap().w_full();
    col().w_full().gap(sizes::SPACE_2).items_start().child(title).child(said).children(step).child(button.build(theme))
}

/// The step "pull request" of the repository at `root`, whose branch has none yet: its title, its text, open it.
pub fn create(app: &Snowkite, id: &str, root: &str, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.create;
    let store = &app.state.store;
    let (Some(session), Some(repo)) = (find(app, id), repo_at(app, id, root)) else { return col() };
    let machine = session.machine.as_deref();
    let forge = repo.remote.as_ref().and_then(|remote| remote.forge.clone()).unwrap_or(Forge::Github);
    let on = store.preferences().and_then(|all| all.forges.as_ref()).and_then(|forges| forges.get(forge.as_str())) == Some(&true);
    let status = app.pull_request.forges.as_ref().and_then(|all| all.iter().find(|status| status.forge == forge));
    let ready = on && status.is_some_and(|status| status.version.is_some() && !status.accounts.is_empty());
    // a device that may not look at the forges is not told to connect them
    if can(store, "forges", machine) && !ready {
        return connect(app, &forge, on, status);
    }
    if repo.commits.is_empty() {
        return col();
    }
    let first = first_title(session, repo);
    let [of_title, of_body] = drafts(root);
    let title = written(app, &of_title, &first);
    let (opening, writing) = (is_busy(app, id, root, "open"), is_busy(app, id, root, "write"));
    let (whose, of) = (id.to_owned(), root.to_owned());
    let writes = icon_button("pr-write", words.write, icons::sparkles()).busy(writing).disabled(opening);
    let writes = writes.on_press(move |app: &mut Snowkite, tx: &mut Tx| write(app, &whose, &of, tx)).build(theme);
    let name = field(app, "pr-title", words.name, &of_title, &first, TITLE).placeholder(words.name).tall().build(theme);
    let body = field(app, "pr-body", words.body, &of_body, "", usize::MAX).placeholder(words.body_placeholder).rows(4, 12).build(theme);
    let draft = format!("create {root} draft");
    let as_draft = switch("pr-draft", words.draft, as_draft(app, root)).on_change(move |app: &mut Snowkite, on, _: &mut Tx| set(app, &draft, on));
    let as_draft = row()
        .w_full()
        .min_h(sizes::HEIGHT_LARGE)
        .gap(sizes::SPACE_3)
        .items_center()
        .child(text(words.draft).font(sizes::BODY).color(c.text_secondary).grow(1.0).a11y_hidden())
        .child(as_draft.build(theme));
    let left = repo.files.iter().filter(|file| file.mine).count();
    if can(store, "gitAct", machine) {
        let refused = app.pull_request.failures.get(&(id.to_owned(), root.to_owned()));
        let refused = refused.map(|outcome| notice(Tone::Bad, words.refused, None, Some(outcome.why.clone().unwrap_or_default()), vec![], theme));
        let (whose, of) = (id.to_owned(), root.to_owned());
        let go = MainAction::new(words.go, move |app: &mut Snowkite, tx: &mut Tx| open(app, &whose, &of, tx)).busy(opening).disabled(js::trim(&title).is_empty() || writing);
        foot(app, refused.into_iter().chain([go.build(app)]));
    }
    let name = row().w_full().gap(sizes::SPACE_1).items_center().child(col().grow(1.0).min_w(0.0).child(name)).child(writes);
    let all = col().w_full().gap(sizes::SPACE_2).child(name).child(body).child(as_draft);
    all.children((left > 0).then(|| quiet((words.left)(left as f64), theme).wrap().w_full()))
}
