//! The look a mod's page is told (`currentTheme` of `src/command/useModPage.tsx`): the tokens of `MOD_TOKENS`
//! (`src/state/mods.ts`) as the window wears them, the name of its style, the language and the wish for less motion.

use serde_json::{Map, Value};
use snowkite_core::state::workspace::modview::theme_for;

use crate::Snowkite;
use crate::theme::sizes;

const COLORS: [&str; 22] = [
    "--color-text",
    "--color-text-secondary",
    "--color-text-muted",
    "--color-accent",
    "--color-accent-text",
    "--color-accent-soft",
    "--color-focus",
    "--color-border",
    "--color-border-strong",
    "--glass-tint",
    "--glass-edge",
    "--menu-solid",
    "--track",
    "--chart-grid",
    "--shade-1",
    "--shade-2",
    "--shade-3",
    "--tone-reply",
    "--tone-permission",
    "--tone-error",
    "--tone-work",
    "--tone-idle",
];
const CHARTS: [&str; 8] = ["--chart-1", "--chart-2", "--chart-3", "--chart-4", "--chart-5", "--chart-6", "--chart-7", "--chart-8"];

/// `reduced`: what the system says of motion.
pub(super) fn told(app: &Snowkite, reduced: bool) -> Value {
    let theme = &app.look.theme;
    let mut told = theme_for(!theme.light, app.state.store.preferences(), reduced);
    let named = theme.colors.named().into_iter().filter(|(name, _)| COLORS.contains(name) || CHARTS.contains(name));
    let mut vars: Map<String, Value> = named.map(|(name, color)| (name.to_owned(), color.hex().into())).collect();
    let words = [
        ("color-scheme", if theme.light { "light" } else { "dark" }.to_owned()),
        // the families of tokens.css
        ("--font-ui", "'Geist Variable', system-ui, -apple-system, 'Segoe UI', sans-serif".to_owned()),
        ("--font-mono", "ui-monospace, 'SF Mono', Menlo, Consolas, monospace".to_owned()),
        ("--radius-sm", format!("{}px", sizes::RADIUS_SM)),
        ("--radius-md", format!("{}px", sizes::RADIUS_MD)),
    ];
    vars.extend(words.map(|(name, value)| (name.to_owned(), value.into())));
    told["vars"] = vars.into();
    told
}
