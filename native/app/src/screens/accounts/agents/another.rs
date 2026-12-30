//! Another account of an agent (`AddAccountDialog`, `src/command/AgentAccounts.tsx`): its name, its key when the agent has
//! a single sign-in per computer, then what signs in to it.

use rune::{Cx, El, TextEdit, TextStyle, Tx, text};
use snowkite_core::protocol::{AddedAgent, ClientMessage, Preferences, WorkerSignIn};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{AccountKind, account_kind, new_account_id};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::words::t;

use super::accounts::MAX_KEY;
use super::catalog::copied;
use super::{actions, hold, muted, preferences, recheck, set, stack, status};
use crate::Snowkite;
use crate::kit::{Button, Dialog, Field, Tone};
use crate::theme::sizes;

const MAX_NAME: usize = 30;

#[derive(Default)]
pub(super) struct Another {
    base: String,
    name: TextEdit,
    key: TextEdit,
    /// its id once it is in the list, waiting for its sign-in
    added: Option<String>,
}

pub(super) fn open(app: &mut Snowkite, base: &str, tx: &mut Tx) {
    app.agents.another = Some(Another { base: base.to_owned(), ..Another::default() });
    tx.focus_when_shown("another-name", false);
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.agents.another = None;
}

fn add(app: &mut Snowkite, tx: &mut Tx) {
    let Some(asked) = &app.agents.another else { return };
    let keyed = account_kind(&asked.base) == Some(AccountKind::Key);
    let (name, key) = (js::trim(&asked.name.text).to_owned(), js::trim(&asked.key.text).to_owned());
    if keyed && key.is_empty() {
        return;
    }
    let known = preferences(app);
    let mut agents = known.agents.clone().unwrap_or_default();
    let id = new_account_id(&asked.base, &agents);
    let number = id.rsplit("--").next().unwrap_or_default();
    let name = if name.is_empty() { format!("{} {number}", agent_name(&asked.base, known)) } else { name };
    agents.push(AddedAgent { id: id.clone(), name, command: None, on: true, model: String::new() });
    if !set(app, Preferences { agents: Some(agents), ..Preferences::default() }, tx) {
        return;
    }
    if keyed {
        app.act(tx, |desk| desk.send(&ClientMessage::AgentAccountKey { cli: id, key: key.into() }));
        close(app, tx);
    } else if let Some(asked) = &mut app.agents.another {
        asked.added = Some(id);
    }
}

pub(super) fn dialog(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let asked = app.agents.another.as_ref()?;
    let theme = &app.look.theme;
    let words = &t().common.accounts.agents;
    let said = &words.account;
    let agent = agent_name(&asked.base, preferences(app));
    let dialog = Dialog::new("agent-another", &(said.title)(&agent)).on_close(close);
    if let Some(id) = &asked.added {
        let ready = status(app).get(id) == Some(&WorkerSignIn::Ready);
        let run = app.state.store.home(None).worker_details.get(id).and_then(|details| details.sign_in.as_deref()).filter(|_| !ready);
        let run = run.map(|run| copied(app, 0, "", run));
        let check = (!ready).then(|| recheck(app, "another-recheck").tone(Tone::Primary).build(theme));
        let done = Button::new("another-done", words.done).tone(if ready { Tone::Primary } else { Tone::Secondary }).on_press(close).build(theme);
        let body = stack(16.0).child(muted(if ready { words.ready_text } else { said.run }, sizes::SMALL, theme)).children(run);
        return Some(dialog.child(body.child(actions(check.into_iter().chain([done]).collect()))).build(theme, cx.window_size()));
    }
    let keyed = account_kind(&asked.base) == Some(AccountKind::Key);
    let about = match asked.base.as_str() {
        _ if !keyed => (said.sign_in)(&agent),
        "gemini" => said.gemini.to_owned(),
        _ => said.copilot.to_owned(),
    };
    let label = |words: &str| text(words.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(19.5)).color(theme.colors.text).a11y_hidden();
    let name = Field::new("another-name", said.name, &asked.name).tall().placeholder(format!("{agent} 2"));
    let name = name.on_edit(|app: &mut Snowkite| &mut app.agents.another.get_or_insert_default().name).on_submit(add);
    let name = name.on_change(|app: &mut Snowkite, _| hold(&mut app.agents.another.get_or_insert_default().name, MAX_NAME));
    let mut body = stack(16.0).child(muted(&about, sizes::SMALL, theme)).child(stack(4.0).child(label(said.name)).child(name.build(theme)));
    if keyed {
        let key = Field::new("another-key", said.key, &asked.key).tall().secret();
        let key = key.on_edit(|app: &mut Snowkite| &mut app.agents.another.get_or_insert_default().key).on_submit(add);
        let key = key.on_change(|app: &mut Snowkite, _| hold(&mut app.agents.another.get_or_insert_default().key, MAX_KEY));
        body = body.child(stack(4.0).child(label(said.key)).child(key.build(theme)).child(muted(said.key_hint, sizes::SMALL, theme)));
    }
    let cancel = Button::new("another-cancel", t().common.accounts.cancel).tone(Tone::Quiet).on_press(close).build(theme);
    let ready = !keyed || !js::trim(&asked.key.text).is_empty();
    let add = Button::new("another-add", words.add).tone(Tone::Primary).disabled(!ready).on_press(add).build(theme);
    Some(dialog.child(body.child(actions(vec![cancel, add]))).build(theme, cx.window_size()))
}
