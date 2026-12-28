//! A script: its fields, what is wrong in them (`src/command/ScriptFields.tsx`).

use rune::{El, col, text};
use serde_json::json;
use snowkite_core::protocol::Script;
use snowkite_core::rules::scripts::{MAX_SCRIPT_KEYS, parse_script};
use snowkite_core::words::t;

use super::fields::Text;
use super::view::Form;
use crate::theme::{Theme, sizes};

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
    let minutes = form.field(Text::Minutes, words.minutes, |field| field);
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
