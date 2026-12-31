//! A step that is a script: how its run ended and what it wrote, and the window of the ones that have no session.

use rune::{Cx, El, ScrollSpec, TextHighlight, Tx, col, row, text};
use snowkite_core::help::format::duration;
use snowkite_core::protocol::{ClientMessage, ScriptOutcome, TeamRun};
use snowkite_core::rules::teams::can_relaunch;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::runs::{script_end, script_runs};
use snowkite_core::words::t;

use super::people::step_words;
use super::{Asked, allowed, find_run};
use crate::kit::{Button, Dialog, Tone};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// Plain text in the font of code: what a script writes is never read as Markdown. `whole`: as tall as it is.
pub(super) fn written(key: &str, words: &str, found: Vec<TextHighlight>, whole: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = text(words.to_owned()).font(sizes::SMALL.mono()).color(c.text).wrap_anywhere().w_full().selectable(true);
    let words = if found.is_empty() { words } else { words.text_highlights(found) };
    let page = col().key(key.to_owned()).w_full().px(12.0).py(8.0).child(words);
    let page = if whole { page } else { page.max_h(254.0).scroll(ScrollSpec::default()) };
    col().w_full().radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.shade_2).border(1.0, c.border).child(page)
}

fn end_of(outcome: &ScriptOutcome) -> String {
    let words = &t().common.script;
    match outcome.code {
        _ if outcome.timed_out => words.timed_out.to_owned(),
        _ if outcome.stopped => words.stopped.to_owned(),
        // killed by a signal, or never started: the outcome does not say which
        None => words.no_code.to_owned(),
        Some(code) => (words.exit_code)(code as f64),
    }
}

pub(super) fn result(key: &str, outcome: &ScriptOutcome, found: Vec<TextHighlight>, whole: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().common.script;
    let said = |words: &str| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted);
    let fact = |icon: Option<El>, name: &str, value: String| {
        let name = row().gap(4.0).items_center().children(icon.map(|icon| icons::sized(icon, sizes::ICON_MD).color(c.text_muted))).child(said(name));
        col().child(name).child(text(value).font(sizes::BODY).color(c.text))
    };
    let facts = row().w_full().flex_wrap().gap(24.0).child(fact(Some(icons::terminal()), words.result, end_of(outcome))).child(fact(
        None,
        words.duration,
        duration(&Words, outcome.ms as i64),
    ));
    let output = if outcome.output.is_empty() { words.no_output } else { &outcome.output };
    col().w_full().gap(12.0).child(facts).child(col().w_full().gap(4.0).child(said(words.output)).child(written(&format!("{key}-output"), output, found, whole, theme)))
}

pub(super) fn dialog(app: &Snowkite, run: &TeamRun, id: &str, cx: &Cx<Snowkite>) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let person = app.room.views.get(&run.id)?.people.iter().find(|person| person.id == id)?;
    let member = run.members.iter().find(|member| member.member_id == id)?;
    let outcome = script_end(Some(member));
    let mut dialog = Dialog::new(&format!("script-{}", run.id), &person.name).on_close(|app: &mut Snowkite, _| app.room.asked = None);
    if let Some(command) = person.script.as_ref().filter(|command| !command.is_empty()) {
        dialog = dialog.child(written("script-command", command, vec![], false, theme));
    }
    if outcome.is_none() {
        let words = if script_runs(member) { t().teams.flow.running } else { step_words(&member.step) };
        dialog = dialog.child(row().role("status").label(words).child(text(words).font(sizes::BODY).color(c.text_muted).a11y_hidden()));
    }
    if let Some(why) = &member.error {
        dialog = dialog.child(row().w_full().role("alert").label(why.clone()).child(text(why.clone()).font(sizes::BODY).color(c.error).wrap().w_full().a11y_hidden()));
    }
    if let Some(outcome) = outcome {
        dialog = dialog.child(result("script", outcome, vec![], false, theme));
    }
    if allowed(app, "relaunchTeamMember") && run.ended != Some(true) && run.halted != Some(true) && can_relaunch(member) {
        dialog = dialog.actions([relaunch(&format!("script-relaunch-{}", run.id), &(t().teams.salon.relaunch)(&person.name), &run.id, id).build(theme)]);
    }
    Some(dialog.build(theme, cx.window_size()))
}

/// The button that launches a step again.
pub(super) fn relaunch(key: &str, label: &str, run: &str, member: &str) -> Button {
    let message = ClientMessage::RelaunchTeamMember { run_id: run.to_owned(), member_id: member.to_owned() };
    Button::new(key, label).icon(icons::reset()).tone(Tone::Primary).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&message));
    })
}

/// Shows a script step of a run, in the window of `tx`.
pub(super) fn open(app: &mut Snowkite, run: &str, member: &str, tx: &Tx) {
    if find_run(app, run).is_some() {
        super::ask(app, run, Asked::Script(member.to_owned()), tx);
    }
}
