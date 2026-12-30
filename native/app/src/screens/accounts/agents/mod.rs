//! The other agents and their catalogue: their rows, their sheet and who draws the images
//! (`src/command/AgentAccounts.tsx`), the ones to add (`AgentCatalog.tsx`), and the page of an agent of the library
//! (`AgentsView.tsx`).

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Link, Span, TextEdit, TextStyle, Tx, col, el, rich, row, text};
use snowkite_core::protocol::{self, ClientMessage, Message, Preferences, WorkerSignIn};
use snowkite_core::rules::custom_command::CustomCommandError;
use snowkite_core::rules::js;
use snowkite_core::state::{Change, desk, store, teams};
use snowkite_core::words::t;

use crate::icons::marks::agent_logo;
use crate::kit::Copied;
use crate::theme::{Colors, Theme, sizes};
use crate::{MAIN, Place, Snowkite};

mod accounts;
mod another;
mod catalog;
mod library;
#[cfg(test)]
mod tests;

pub use accounts::{entry, signed_in};
#[cfg(test)]
use catalog::open_catalog;
pub use catalog::{catalog, grid, recheck, search, start_catalog, step};
pub use library::library;

#[derive(Default)]
pub struct Agents {
    /// the agent whose sheet is open
    sheet: Option<String>,
    /// one closed on something not saved keeps it
    sheets: HashMap<String, accounts::Sheet>,
    /// the menu of who draws the images
    images: bool,
    offers: catalog::Offers,
    /// another account of an agent being added
    another: Option<another::Another>,
    /// the agents of the catalogue whose program is on this computer: none until the server said so
    found: Option<Vec<String>>,
    copied: [Copied; 2],
    /// the agents of the library changed here
    roles: BTreeMap<String, library::Role>,
}

fn preferences(app: &Snowkite) -> &Preferences {
    static NONE: LazyLock<Preferences> = LazyLock::new(Preferences::default);
    app.state.store.preferences().unwrap_or(&NONE)
}

fn status(app: &Snowkite) -> &BTreeMap<String, WorkerSignIn> {
    &app.state.store.home(None).worker_status
}

/// Asks for a change of the settings: false, and said, when the server is not there.
fn set(app: &mut Snowkite, preferences: Preferences, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences: Box::new(preferences) }))
}

fn make_default(app: &mut Snowkite, cli: &str, tx: &mut Tx) {
    set(app, Preferences { default_provider: Some(cli.to_owned()), ..Preferences::default() }, tx);
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

/// Tells the server without a word when it is not there.
fn tell(app: &Snowkite, message: &ClientMessage) -> bool {
    serde_json::to_value(message).is_ok_and(|message| app.outbox.send(&message))
}

pub fn command_error(error: CustomCommandError) -> &'static str {
    let words = &t().common.accounts.agents.invalid;
    match error {
        CustomCommandError::Empty => words.empty,
        CustomCommandError::Operator => words.operator,
        CustomCommandError::Unclosed => words.unclosed,
        CustomCommandError::NoProgram => words.no_program,
    }
}

const NODE_SITE: &str = "nodejs.org";

/// A sentence that may send to Node's site: its address in it opens it.
pub fn node_text(words: &str, font: TextStyle, theme: &Theme) -> El {
    let c = &theme.colors;
    let Some(at) = words.find(NODE_SITE) else { return muted(words, font, theme) };
    let place = at..at + NODE_SITE.len();
    let span = Span::new(place.start, place.end).color(c.accent).underline(c.accent);
    let body = rich(words.to_owned(), vec![span]).font(font).color(c.text_muted).wrap().w_full();
    body.link(Link::new(place, format!("https://{NODE_SITE}"))).on_link(|_: &mut Snowkite, url, tx: &mut Tx| {
        // refused by the system: the address is written there to be read
        let _ = tx.open_url(url);
    })
}

/// An agent's logo in a round badge: `icons::marks::agent_badge` keeps its logo small in one this large.
fn badge(cli: &str, missing: bool, size: f32, c: &Colors) -> El {
    let ink = match snowkite_core::rules::providers::base_of(cli).as_str() {
        _ if missing => c.text_muted,
        "codex" => c.codex,
        "gemini" => c.gemini,
        "kimi" => c.kimi,
        "opencode" => c.opencode,
        _ => c.custom_agent,
    };
    let badge = el().size(size, size).center().radius(size / 2.0);
    let badge = if missing { badge.border(1.0, c.line).border_dash(3.0, 3.0) } else { badge.fill(ink.alpha(0.14)).border(1.0, ink.alpha(0.24)) };
    // an even number of points, as the page rounds it
    badge.child(agent_logo(cli, (size * 0.31).round() * 2.0).color(ink)).a11y_hidden()
}

/// A few words set apart after a name: the default one, one installed.
fn tag(words: &str, ink: rune::Color, ground: rune::Color) -> El {
    row().px(8.0).py(1.0).radius(sizes::RADIUS_SM).fill(ground).shrink().child(text(words.to_owned()).font(sizes::LABEL).color(ink).nowrap())
}

fn muted(words: &str, font: TextStyle, theme: &Theme) -> El {
    text(words.to_owned()).font(font).color(theme.colors.text_muted).wrap().w_full()
}

/// What a field takes, in UTF-16 units: the server cuts what is longer.
fn hold(edit: &mut TextEdit, most: usize) {
    if js::len(&edit.text) > most {
        let kept = js::head(&edit.text, most);
        edit.replace_text(kept.as_str());
    }
}

/// The buttons at the foot of what a dialog shows.
fn actions(buttons: Vec<El>) -> El {
    row().w_full().gap(8.0).justify_end().items_center().children(buttons)
}

/// What is said, under what it is about.
fn stack(gap: f32) -> El {
    col().w_full().gap(gap)
}

impl Place for Agents {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        if cx.window_key().unwrap_or(MAIN) != MAIN {
            return None;
        }
        #[cfg(test)]
        if let Some(dialog) = catalog::dialog(app, cx) {
            return Some(dialog);
        }
        another::dialog(app, cx).or_else(|| accounts::sheet(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Preferences) => accounts::follow(app),
            // it may have been installed elsewhere, on another server
            Change::Store(store::Change::Server) => {
                app.agents.found = None;
                catalog::ask(app);
            }
            Change::Teams(teams::Change::Agents) => library::follow(app),
            Change::Desk(desk::Change::Dialogs) if !app.state.desk.ui().settings_open => {
                accounts::close(app, tx);
                app.agents.images = false;
            }
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, message: &str, _: &mut Tx) {
        if !message.contains("\"workerStatus\"") {
            return;
        }
        if let Some(Message::WorkerStatus { catalog_found, machine: None, .. }) = protocol::parse(message) {
            app.agents.found = catalog_found.or(app.agents.found.take());
            app.agents.offers.checking = None;
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        let mut changed = catalog::poll(app, tx);
        for copied in &mut app.agents.copied {
            changed |= copied.poll(now);
        }
        changed | library::poll(app, tx)
    }
}
