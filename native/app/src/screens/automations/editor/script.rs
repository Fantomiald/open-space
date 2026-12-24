//! A script: its fields, what is wrong in them, and what a run of one gave (`src/command/ScriptFields.tsx`).

use atrium_core::help::format;
use atrium_core::protocol::{Script, ScriptOutcome};
use atrium_core::rules::scripts::{MAX_SCRIPT_KEYS, parse_script};
use atrium_core::state::list::labels::Words;
use atrium_core::words::t;
use rune::{El, ScrollSpec, col, row, text};
use serde_json::json;

use super::fields::Text;
use super::view::Form;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// Whether a key may have this name, as the server checks it.
pub fn is_key(name: &str) -> bool {
    parse_script(&json!({ "command": "x", "keys": [name] })).is_some()
}

fn labelled(label: &str, field: El, theme: &Theme) -> El {
    let label = text(label.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted).a11y_hidden();
    // keyed: what comes or goes above it must not take the keyboard from it
    col().w_full().gap(4.0).child(label).child(field)
}

/// A script's command, time and keys.
pub fn fields(form: &Form, script: &Script) -> El {
    let words = &t().common.script;
    let theme = form.theme;
    let c = &theme.colors;
    let field = |what: Text, label: &str, field: El| labelled(label, field, theme).key(format!("{}-field", what.key()));
    let command = form.field(Text::Command, words.command, |field| field.placeholder("npm test").rows(3, 12).code());
    let minutes = col().w(128.0).child(form.field(Text::Minutes, words.minutes, |field| field));
    let keys = form.field(Text::Keys, words.keys, |field| field.placeholder("GITHUB_TOKEN").rows(2, 12).code());
    let wrong = script.keys.iter().find(|name| !is_key(name)).map(|name| (words.bad_key)(name));
    let once: std::collections::BTreeSet<&String> = script.keys.iter().collect();
    let many = (once.len() > MAX_SCRIPT_KEYS).then(|| (words.too_many_keys)(MAX_SCRIPT_KEYS as f64));
    let errors = [("wrong", wrong), ("many", many)].into_iter().filter_map(|(key, said)| {
        let said = said?;
        Some(text(said).key(format!("auto-script-{key}")).font(sizes::SMALL).color(c.error).wrap().w_full().role("alert"))
    });
    col()
        .w_full()
        .gap(12.0)
        .child(field(Text::Command, words.command, command))
        .child(text(words.note).key("auto-script-note").font(sizes::SMALL).color(c.text_muted).wrap().w_full())
        .child(field(Text::Minutes, words.minutes, minutes))
        .child(field(Text::Keys, words.keys, keys))
        .children(errors.collect::<Vec<_>>())
}

fn end_of(outcome: &ScriptOutcome) -> String {
    let words = &t().common.script;
    if outcome.timed_out {
        return words.timed_out.to_owned();
    }
    if outcome.stopped {
        return words.stopped.to_owned();
    }
    // no code: killed by a signal, or never started; the outcome does not say which
    outcome.code.map_or_else(|| words.no_code.to_owned(), |code| (words.exit_code)(code as f64))
}

/// How a run of a script ended and what it wrote, as plain text: a script's output is never read as Markdown.
pub fn result(app: &Atrium, key: &str, outcome: &ScriptOutcome) -> El {
    let words = &t().common.script;
    let c = &app.look.theme.colors;
    let small = |said: &str| text(said.to_owned()).font(sizes::SMALL).color(c.text_muted);
    let fact = |icon: Option<El>, name: &str, said: String| {
        let name = row().gap(4.0).items_center().children(icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(c.text_muted))).child(small(name));
        col().child(name).child(text(said).font(sizes::BODY).color(c.text))
    };
    let facts = row().w_full().flex_wrap().gap(24.0).child(fact(Some(icons::terminal()), words.result, end_of(outcome))).child(fact(
        None,
        words.duration,
        format::duration(&Words, outcome.ms as i64),
    ));
    let output = if outcome.output.is_empty() { words.no_output } else { &outcome.output };
    let output = text(output.to_owned()).font(sizes::SMALL.mono()).color(c.text).wrap_anywhere().w_full().selectable(true);
    let output = col()
        .key(format!("{key}-output"))
        .w_full()
        .max_h(256.0)
        .px(12.0)
        .py(8.0)
        .radius(sizes::RADIUS_MD)
        .border(1.0, c.border)
        .fill(c.canvas)
        .role("region")
        .label(words.output)
        .scroll(ScrollSpec::default())
        .child(output);
    col().key(key.to_owned()).w_full().gap(12.0).child(facts).child(col().w_full().gap(4.0).child(small(words.output)).child(output))
}
