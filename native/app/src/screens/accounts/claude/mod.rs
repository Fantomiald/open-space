//! The Claude accounts and their usage (`src/command/Accounts.tsx`): the switch of the header, the accounts in the
//! settings, the dialog that adds one, and who takes over at a limit.

use rune::{Cx, El, TextEdit, Tx, el};
use snowkite_core::protocol::{AccountInfo, ClientMessage, LoginStep, Preferences, WorkerCli};
use snowkite_core::state::{Change, accounts};
use snowkite_core::words::t;

use crate::kit::over::helped_beside;
use crate::kit::{Button, Tone};
use crate::screens::accounts::roster;
use crate::{Place, Snowkite, icons};

mod api;
mod dialog;
mod menu;
pub(super) mod panel;
pub(super) mod read;
pub(super) mod relay;
#[cfg(test)]
mod tests;
pub(super) mod usage;

pub use relay::relays;
pub use usage::reset_label;

#[derive(Default)]
pub struct Claude {
    menu: Option<menu::Open>,
    /// the line of the header's menu whose card is shown
    pointed: Option<String>,
    /// the account whose name is being written
    renaming: Option<String>,
    rename: TextEdit,
    /// signing out is asked
    leaving: bool,
    adder: dialog::Adder,
    pub(super) carry: roster::Carry,
}

#[cfg(test)]
impl Claude {
    fn key_text(&self) -> &str {
        self.adder.key_text()
    }
    fn carries(&self) -> bool {
        self.carry.carries()
    }
    fn rename_text(&self) -> &str {
        &self.rename.text
    }
}

impl Place for Claude {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let dialog = if menu::is_main(cx.window_key()) { dialog::overlay(app, cx) } else { None };
        match (dialog, menu::overlay(app, cx)) {
            (Some(dialog), Some(menu)) => Some(el().absolute(0.0, 0.0).w_full().h_full().child(dialog).child(menu)),
            (dialog, menu) => dialog.or(menu),
        }
    }

    fn poll(app: &mut Snowkite, _: f64, _: &mut Tx) -> bool {
        let adds = std::mem::take(&mut app.settings.adding);
        if adds {
            dialog::add(app);
        }
        roster::poll(app) | adds
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if *change == Change::Accounts(accounts::Change::Accounts) {
            menu::follow(app, tx);
            dialog::follow(app);
            app.claude.renaming = app.claude.renaming.take().filter(|id| read::find(app, id).is_some());
        }
    }
}

/// Sends it; false, said to the user, when it cannot leave.
fn tell(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

fn keep(app: &mut Snowkite, preferences: Preferences, tx: &mut Tx) -> bool {
    tell(app, &ClientMessage::Preferences { preferences: Box::new(preferences) }, tx)
}

/// The agent new sessions start on in place of Claude, while it can.
fn agent_in_use(app: &Snowkite) -> Option<WorkerCli> {
    let wanted = read::preferences(app).default_provider.as_deref()?;
    read::agents(app).into_iter().find(|cli| cli == wanted && read::is_ready(app, cli))
}

/// Whether new sessions have more than one account or agent to start on: the switch then carries the usage.
pub fn several(app: &Snowkite) -> bool {
    let accounts = app.state.accounts.accounts().len();
    accounts > 0 && accounts + read::agents(app).iter().filter(|cli| read::is_ready(app, cli)).count() > 1
}

/// The accounts, as a section of the settings.
pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    panel::panel(app, cx)
}

/// Closes the dialog that adds one: an agent of the catalogue was added.
pub fn added(app: &mut Snowkite) {
    dialog::close(app);
}

/// The account in use, in the header, and its menu; nothing without a choice to make.
pub fn switcher(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    if !several(app) { el() } else { helped_beside(menu::header_button(app, cx)) }
}

/// The choice of an account in a form or a setting.
#[derive(Clone, Default)]
pub struct AccountField {
    /// its button is keyed `<key>-trigger`, a choice `<key>-item-<id>`
    pub key: String,
    pub value: String,
    /// a first choice for none of them, said so: the value is then empty, and the account of this computer is "main"
    pub inherit: Option<String>,
    pub heading: String,
}

impl AccountField {
    fn current<'a>(&self, app: &'a Snowkite) -> Option<&'a AccountInfo> {
        if self.inherit.is_none() {
            return read::find(app, &self.value).or(read::default_first(app).first().copied());
        }
        if self.value.is_empty() {
            return None;
        }
        // one that is gone shows the first, as on the page
        let id = if self.value == "main" { "" } else { &self.value };
        read::find(app, id).or(read::default_first(app).first().copied())
    }
}

/// `pick` is told the one chosen. Nothing while there is a single account.
pub fn account_field(app: &Snowkite, field: AccountField, pick: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static, cx: &mut Cx<Snowkite>) -> El {
    menu::field_button(app, field, std::rc::Rc::new(pick), cx)
}

/// A menu of accounts with `picked` shown; `pick` is told the one chosen. For more than one on a screen, [`account_field`].
pub fn picker(app: &Snowkite, picked: &str, pick: fn(&mut Snowkite, &str, &mut Tx), cx: &mut Cx<Snowkite>) -> El {
    let heading = t().common.accounts.session.to_owned();
    account_field(app, AccountField { key: "account-picker".into(), value: picked.to_owned(), inherit: None, heading }, pick, cx)
}

/// What signs an account in again: the name of its button, its help, and what is asked. While the browser waits it opens
/// its page again.
pub fn sign_in(app: &Snowkite, account: &AccountInfo) -> (&'static str, &'static str, ClientMessage) {
    let words = &t().common.accounts;
    let main = account.id.is_empty();
    let busy = if main { app.state.accounts.claude().and_then(|claude| claude.busy.as_ref()) } else { account.claude.busy.as_ref() };
    let (name, help) = match busy {
        Some(LoginStep::Login) => (words.reopen_sign_in, words.signing_in),
        _ => (if account.expired { words.sign_in_again } else { words.login }, words.add_hint),
    };
    (name, help, if main { ClientMessage::ClaudeLogin } else { ClientMessage::AccountLogin { id: account.id.clone() } })
}

/// The button that signs an account in again, wherever that account cannot answer: `key`, of its element; `primary`: it is
/// what is to be done there.
pub fn sign_in_button(app: &Snowkite, account: &str, key: &str, primary: bool, _: &mut Cx<Snowkite>) -> El {
    let Some(account) = read::find(app, account) else { return el() };
    let (name, help, message) = sign_in(app, account);
    let button = Button::new(key, name).icon(icons::login()).help(help).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &message, tx);
    });
    if primary { button.tone(Tone::Primary) } else { button.small() }.build(&app.look.theme)
}

/// The mark of an account.
pub fn badge(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    read::find(app, id).map_or_else(el, |account| read::account_badge(account, 24.0, &app.look.theme))
}
