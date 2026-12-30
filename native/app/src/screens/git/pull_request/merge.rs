//! The step "merge": the way chosen, the words of the commit it makes, and the button that asks before it acts.

use rune::{Cx, El, Tx, col};
use snowkite_core::protocol::{MergeMethod, PrAction, PrDetail, PrPilot, PullRequestState};
use snowkite_core::rules::js;
use snowkite_core::state::git::places::places_of;
use snowkite_core::words::t;

use super::{field, is_busy, read, run, runs, sent, written};
use crate::Snowkite;
use crate::screens::git::panel::parts::{Choice, MainAction, foot, quiet};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;

const TITLE: usize = 256;

/// The way chosen for it, else that of the settings, else the repository's first: among those it allows.
fn method_of(app: &Snowkite, detail: &PrDetail, pilot: &PrPilot) -> Option<MergeMethod> {
    let preferred = app.state.store.preferences().and_then(|all| all.git_merge.as_ref());
    let chosen = [pilot.method.as_ref(), preferred].into_iter().flatten().find(|method| detail.methods.contains(method));
    chosen.or(detail.methods.first()).cloned()
}

/// The drafts of the commit's words, and what they say until written.
fn words_of(detail: &PrDetail, method: &MergeMethod) -> [(String, String); 2] {
    let key = format!("merge {} {}", detail.url, method.as_str());
    let first = match method {
        MergeMethod::Merge => [format!("Merge pull request #{} from {}", detail.number, detail.head), detail.title.clone()],
        _ => [format!("{} (#{})", detail.title, detail.number), detail.body.clone()],
    };
    let [title, body] = first;
    [(format!("{key} title"), title), (format!("{key} body"), body)]
}

/// Asks, then merges what the question was about: a commit that came since is refused by the forge.
fn press(app: &mut Snowkite, id: &str, url: &str, note: &str, tx: &mut Tx) {
    let words = &t().git.pr;
    let Some(on) = read(app, id, url) else { return };
    let Some(method) = method_of(app, on.detail, on.pilot) else { return };
    let head_sha = on.detail.head_sha.clone();
    let drafts = words_of(on.detail, &method);
    let ask = Ask::new((words.merge_question)(on.detail.number as f64), words.merge).said(note).harmless();
    let (id, url) = (id.to_owned(), url.to_owned());
    let act = move |app: &mut Snowkite, tx: &mut Tx| {
        let said = drafts.each_ref().map(|(draft, first)| written(app, draft, first));
        let words = (method != MergeMethod::Rebase).then(|| said.clone());
        let (title, body) = words.map(|[title, body]| (js::trim(&title).to_owned(), body)).unzip();
        let action = PrAction::Merge { method: method.clone(), head_sha: head_sha.clone(), title, body };
        let drafts = drafts.clone();
        run(app, &id, &url, action, tx, move |app, ok, _| {
            for ((draft, first), text) in drafts.iter().zip(&said).filter(|_| ok) {
                sent(app, draft, first, text);
            }
        });
    };
    sure::ask(app, ask, act, tx);
}

/// The other open pull requests of the session, to be merged with this one.
fn others(app: &Snowkite, id: &str, url: &str) -> Vec<String> {
    let (Some(session), Some(state)) = (super::find(app, id), app.state.git.state(id)) else { return vec![] };
    let places = places_of(&state.repos, session.pull_requests.as_deref().unwrap_or_default());
    let open = places.iter().filter_map(|place| place.link).filter(|link| link.url != url && link.state == PullRequestState::Open);
    let ours = open.filter(|link| app.state.git.pull_request(id, &link.url).and_then(|entry| entry.detail.as_ref()).is_none_or(|detail| detail.mine));
    ours.map(|link| format!("{} #{}", link.repo.split('/').nth(1).unwrap_or(&link.repo), link.number)).collect()
}

/// The ways the repository allows, none when there is only one.
fn choices(app: &Snowkite, id: &str, url: &str) -> Vec<Choice> {
    let Some(on) = read(app, id, url) else { return vec![] };
    let words = &t().git.pr;
    let now = method_of(app, on.detail, on.pilot);
    let choice = |method: &MergeMethod| {
        let name = words.methods.get(method.as_str()).unwrap_or_default();
        let choice = Choice::new(name, runs(id, url, PrAction::Method { method: method.clone() }));
        choice.text(words.method_texts.get(method.as_str()).unwrap_or_default()).checked(Some(method) == now.as_ref())
    };
    on.detail.methods.iter().map(choice).collect()
}

/// The step "merge": what blocks it, and the way chosen.
pub fn merge(app: &Snowkite, id: &str, url: &str, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().git.pr;
    let Some(on) = read(app, id, url).filter(|on| on.detail.state != PullRequestState::Merged) else { return col() };
    let detail = on.detail;
    let Some(method) = method_of(app, detail, on.pilot).filter(|_| detail.can_write) else {
        return quiet(words.cannot_merge, theme).wrap().w_full();
    };
    let rebases = method == MergeMethod::Rebase;
    let [(of_title, first_title), (of_body, first_body)] = words_of(detail, &method);
    if on.allowed {
        let others = others(app, id, url);
        let name = words.methods.get(method.as_str()).unwrap_or_default();
        let note = if others.is_empty() { (words.merge_note)(name, &detail.base) } else { (words.also)(&others) };
        let (whose, of, about) = (id.to_owned(), url.to_owned(), note.clone());
        let go = MainAction::new(words.merge, move |app: &mut Snowkite, tx: &mut Tx| press(app, &whose, &of, &about, tx));
        let nameless = !rebases && js::trim(&written(app, &of_title, &first_title)).is_empty();
        let mut go = go.note(Some(note)).busy(is_busy(app, id, url, "merge")).disabled(nameless);
        if detail.methods.len() > 1 {
            let (whose, of) = (id.to_owned(), url.to_owned());
            go = go.choices(&format!("merge-{id}"), move |app| choices(app, &whose, &of));
        }
        foot(app, [go.build(app)]);
    }
    if rebases {
        return quiet(words.keeps_messages, theme).wrap().w_full();
    }
    let title = field(app, "pr-merge-title", words.subject, &of_title, &first_title, TITLE).placeholder(words.subject).tall();
    let body = field(app, "pr-merge-body", words.message, &of_body, &first_body, usize::MAX).placeholder(words.message).rows(3, 12);
    col().w_full().gap(sizes::SPACE_2).child(title.build(theme)).child(body.build(theme))
}
