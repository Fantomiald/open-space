//! The agents to add: a grid of the built-in ones and of the catalogue, one agent's page with what installs it or the
//! button that adds it, and the form for a command of the user's own.
//!
//! A dialog draws it with [`catalog`], after
//! [`start_catalog`]; one that puts something between the search and the grid draws [`search`], [`grid`] and
//! [`step`] itself.

use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{Cursor, Cx, El, Shadow, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, WorkerSignIn};
use snowkite_core::rules::custom_command::{MAX_CUSTOM_COMMAND, parse_custom_command};
use snowkite_core::rules::js;
use snowkite_core::state::accounts::agents::{agent_default, agent_name};
use snowkite_core::state::accounts::catalog::{AgentOffer, OfferState, agent_offers, catalog_agent, few_offers, offer_state, own_agent_id, with_agent};
use snowkite_core::state::accounts::setup::{install_command, sign_in_line};
use snowkite_core::words::t;

use super::{actions, command_error, hold, make_default, muted, node_text, preferences, set, stack, status, tag, tell};
use crate::desktop::files::open_link;
use crate::icons::marks::agent_logo;
#[cfg(test)]
use crate::kit::Dialog;
use crate::kit::shown::{copy_button, copyable};
use crate::kit::{Button, Field, Tone, ring};
use crate::screens::menus::Action;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MAX_NAME: usize = 30;
/// How long an answer is waited for before the agents can be looked for again, in seconds.
const WAIT: f64 = 15.0;
const NOTE: TextStyle = sizes::SMALL;

#[derive(Clone, Default, PartialEq)]
enum Step {
    #[default]
    Grid,
    Agent(String),
    Own,
}

/// What the catalogue keeps while it is shown.
#[derive(Default)]
pub(super) struct Offers {
    /// in the dialog of its own, which only the tests open: elsewhere another dialog draws the catalogue
    #[cfg(test)]
    open: bool,
    /// what closes the dialog that shows it; none until it was shown
    done: Option<Action>,
    query: TextEdit,
    all: bool,
    step: Step,
    name: TextEdit,
    command: TextEdit,
    /// until when the agents are being looked for
    pub(super) checking: Option<f64>,
}

/// Shows the catalogue in a dialog of its own.
#[cfg(test)]
pub(super) fn open_catalog(app: &mut Snowkite, tx: &mut Tx) {
    start_catalog(app, close, tx);
    app.agents.offers.open = true;
}

#[cfg(test)]
fn close(app: &mut Snowkite, _: &mut Tx) {
    app.agents.offers = Offers::default();
}

/// The catalogue from its start, for a dialog that draws it; `done` is told when it is over.
pub fn start_catalog(app: &mut Snowkite, done: impl Fn(&mut Snowkite, &mut Tx) + 'static, tx: &mut Tx) {
    app.agents.offers = Offers { done: Some(Rc::new(done)), ..Offers::default() };
    ask(app);
    tx.focus_when_shown("agent-search", false);
}

/// Which agents are here: the server says it when it is asked, and what it says as it starts is not heard by a screen.
pub(super) fn ask(app: &Snowkite) {
    if app.agents.found.is_none() && app.agents.offers.done.is_some() {
        tell(app, &ClientMessage::CheckSetup);
    }
}

fn done(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(done) = app.agents.offers.done.clone() {
        done(app, tx);
    }
    go(app, Step::Grid);
}

fn go(app: &mut Snowkite, step: Step) {
    app.agents.offers.step = step;
    app.agents.offers.checking = None;
}

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let over = app.agents.offers.checking.is_some_and(|until| tx.clock() >= until);
    if over {
        app.agents.offers.checking = None;
    }
    over
}

#[cfg(test)]
pub(super) fn dialog(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let body = app.agents.offers.open.then(|| catalog(app, cx))?;
    Some(Dialog::new("agent-offers", t().common.accounts.agents.others).child(body).on_close(close).build(&app.look.theme, cx.window_size()))
}

/// The catalogue: the search and the grid, then the page of the agent picked.
pub fn catalog(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    step(app).unwrap_or_else(|| stack(16.0).child(search(app)).child(grid(app)))
}

/// What replaces the grid: the page of an agent, or the form for a command. None while the grid is shown.
pub fn step(app: &Snowkite) -> Option<El> {
    match &app.agents.offers.step {
        Step::Grid => None,
        Step::Agent(cli) => Some(offer(app, cli)),
        Step::Own => Some(own(app)),
    }
}

/// What is typed in the search, for a dialog that offers something else before it.
pub fn search(app: &Snowkite) -> El {
    let label = t().common.accounts.agents.search;
    let field = Field::new("agent-search", label, &app.agents.offers.query).placeholder(label).icon(icons::search()).tall();
    field.on_edit(|app: &mut Snowkite| &mut app.agents.offers.query).build(&app.look.theme)
}

/// The agents on offer, a few of them until all are asked for or something is searched.
pub fn grid(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let words = &t().common.accounts.agents;
    let offers = &app.agents.offers;
    let (known, status, found) = (preferences(app), status(app), app.agents.found.as_deref().unwrap_or_default());
    let whole = offers.all || !js::trim(&offers.query.text).is_empty();
    let every = agent_offers(known, status, found, &offers.query.text);
    let count = every.len();
    let shown = if whole { every } else { few_offers(known, status, found) };
    let lines = shown.chunks(2).enumerate().map(|(at, two)| {
        let empty = (two.len() < 2).then(|| el().grow(1.0).flex_basis(0.0));
        row().key(format!("offers-{at}")).w_full().gap(8.0).children(two.iter().map(|offer| tile(offer, theme))).children(empty)
    });
    let all = (!whole).then(|| {
        let press = |app: &mut Snowkite, _: &mut Tx| app.agents.offers.all = true;
        Button::new("offer-all", (words.see_all)(count as f64)).tone(Tone::Quiet).on_press(press).build(theme)
    });
    let press = |app: &mut Snowkite, tx: &mut Tx| {
        go(app, Step::Own);
        tx.focus_when_shown("own-name", false);
    };
    let own = Button::new("offer-own", words.own).icon(icons::terminal()).tone(Tone::Quiet).on_press(press).build(theme);
    stack(8.0).children(lines).child(row().key("offers-more").w_full().gap(8.0).justify_between().children(all).child(own))
}

fn tile(offer: &AgentOffer, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().common.accounts.agents;
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let logo = row().size(32.0, 32.0).center().child(agent_logo(&offer.cli, 18.0).color(c.text));
    let (state, said) = match offer.state {
        OfferState::Added => (Some(icons::sized(icons::check(), sizes::ICON_MD).color(c.text_muted)), Some(words.in_list)),
        OfferState::Here => (Some(tag(words.here, c.accent, c.accent_soft)), Some(words.here)),
        OfferState::Missing => (None, None),
    };
    let body = row().key(format!("offer-{}", offer.cli)).grow(1.0).flex_basis(0.0).min_w(0.0).h(40.0).pl(8.0).pr(12.0).gap(8.0).items_center();
    let body = body.radius(sizes::RADIUS_MD).fill(c.node).box_shadow(edge).hover_fill(c.tint_2).focus_fill(c.tint_2).cursor(Cursor::Pointer).child(logo);
    let body = body.child(text(offer.name.clone()).key("name").font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0)).children(state);
    let body = match said {
        Some(said) => body.help(said),
        None => body.help_when_descendant_truncated("name", offer.name.clone(), None),
    };
    let cli = offer.cli.clone();
    let tile = headless::Button::new(ring(body, theme)).label(offer.name.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        go(app, Step::Agent(cli.clone()));
        tx.focus_when_shown("offer-back", false);
    });
    match said {
        Some(said) => tile.description(said),
        None => tile,
    }
    .build()
}

/// A line to copy, under what it does. `slot`: which of the two says it was copied.
fn copied(app: &Snowkite, slot: usize, title: &str, line: &str) -> El {
    let theme = &app.look.theme;
    let button = copy_button(&format!("offer-copy-{slot}"), line, &app.agents.copied[slot], move |app: &mut Snowkite| &mut app.agents.copied[slot]);
    stack(8.0).child(muted(title, NOTE, theme)).child(copyable(line, false, button, theme))
}

/// One agent of the grid: how to install it, the button that adds it, or how it stands once it is in the list.
fn offer(app: &Snowkite, cli: &str) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts.agents;
    let known = preferences(app);
    let statuses: &BTreeMap<String, WorkerSignIn> = status(app);
    let entry = catalog_agent(cli);
    let name = entry.map_or_else(|| agent_name(cli, known), |entry| entry.name.clone());
    let state = offer_state(cli, known, statuses, app.agents.found.as_deref().unwrap_or_default());
    let status = statuses.get(cli);
    let needs_node = app.state.store.home(None).lacks_node(cli);
    let install = install_command(cli, cfg!(windows));
    let sign_in = sign_in_line(cli);
    let said = match (state, status) {
        (OfferState::Missing, _) => words.missing_text,
        (OfferState::Here, _) => words.here_text,
        (_, Some(WorkerSignIn::Ready)) => words.ready_text,
        (_, Some(_)) => words.signed_out,
        (_, None) => words.not_found,
    };
    let why = needs_node.then(|| (words.needs_node)(&name));

    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let logo = row().size(44.0, 44.0).center().radius(sizes::RADIUS_MD).fill(c.node).box_shadow(edge).child(agent_logo(cli, 22.0).color(c.text));
    let title = text(name.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(21.0)).color(c.text).truncate();
    let head = row().w_full().gap(12.0).items_center().child(logo).child(col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(2.0).child(title).child(node_text(
        why.as_deref().unwrap_or(said),
        NOTE,
        theme,
    )));
    let head = head.children(entry.map(|entry| {
        let site = entry.site.clone();
        let words = text(words.site).font(NOTE).color(c.text_muted).group_color(c.text).a11y_hidden();
        let icon = icons::sized(icons::external_link(), sizes::ICON_XS).color(c.text_muted).group_color(c.text);
        let body = row().key("offer-site").gap(4.0).items_center().radius(sizes::RADIUS_XS).hover_group().cursor(Cursor::Pointer).child(words).child(icon);
        let open = move |_: &mut Snowkite, tx: &mut Tx| {
            open_link(&site, tx);
        };
        headless::Button::new(ring(body, theme)).label(t().common.accounts.agents.site).on_press(open).build().role("link")
    }));

    let mut body = stack(16.0).child(head);
    if state == OfferState::Missing && !needs_node {
        body = if !install.is_empty() {
            body.child(copied(app, 0, words.install, &install))
        } else if entry.is_some() {
            body.child(muted(&(words.install_on_site)(&name), sizes::BODY, theme))
        } else {
            body
        };
    }
    if let Some(entry) = entry.filter(|_| state == OfferState::Here) {
        body = body.child(copied(app, 0, words.runs, &entry.command));
    }
    if state == OfferState::Missing && !install.is_empty() && !sign_in.is_empty() || status == Some(&WorkerSignIn::SignedOut) {
        body = body.child(if sign_in.is_empty() { muted(&(words.sign_in_own)(&name), sizes::BODY, theme) } else { copied(app, 1, words.sign_in, &sign_in) });
    }

    let mut buttons = vec![back(theme)];
    if state == OfferState::Missing || state == OfferState::Added && status != Some(&WorkerSignIn::Ready) {
        buttons.push(recheck(app, "offer-recheck").tone(Tone::Primary).build(theme));
    } else if state == OfferState::Here {
        let id = cli.to_owned();
        let add = Button::new("offer-add", (words.add_named)(&name)).tone(Tone::Primary);
        buttons.push(add.on_press(move |app: &mut Snowkite, tx: &mut Tx| add_agent(app, &id, tx)).build(theme));
    } else {
        if agent_default(known, statuses).as_deref() != Some(cli) {
            let id = cli.to_owned();
            let first = Button::new("offer-default", t().common.accounts.make_default);
            buttons.push(first.on_press(move |app: &mut Snowkite, tx: &mut Tx| make_default(app, &id, tx)).build(theme));
        }
        buttons.push(Button::new("offer-done", words.done).tone(Tone::Primary).on_press(done).build(theme));
    }
    body.child(actions(buttons))
}

fn back(theme: &Theme) -> El {
    let press = |app: &mut Snowkite, tx: &mut Tx| {
        go(app, Step::Grid);
        tx.focus_when_shown("agent-search", false);
    };
    Button::new("offer-back", t().common.accounts.back).tone(Tone::Quiet).on_press(press).build(theme)
}

/// The button that looks for the agents again, held until the server answers.
pub fn recheck(app: &Snowkite, key: &str) -> Button {
    let words = &t().common.accounts.agents;
    let checking = app.agents.offers.checking.is_some();
    let button = Button::new(key, if checking { words.checking } else { words.recheck }).icon(icons::refresh());
    button.busy(checking).on_press(look_again)
}

/// Looks for the agents again, one installed or signed in to since included.
fn look_again(app: &mut Snowkite, tx: &mut Tx) {
    if app.act(tx, |desk| desk.send(&ClientMessage::CheckSetup)) {
        let until = tx.clock() + WAIT;
        app.agents.offers.checking = Some(until);
        tx.wake_at(until);
    }
}

fn add_agent(app: &mut Snowkite, cli: &str, tx: &mut Tx) {
    if let Some(entry) = catalog_agent(cli) {
        set(app, with_agent(preferences(app), cli, &entry.name, &entry.command), tx);
    }
}

fn add_own(app: &mut Snowkite, tx: &mut Tx) {
    let offers = &app.agents.offers;
    let (name, line) = (js::trim(&offers.name.text), js::trim(&offers.command.text));
    let Ok(command) = parse_custom_command(line) else { return };
    let program = command.program.rsplit(['/', '\\']).next().unwrap_or_default();
    let known = preferences(app);
    let change = with_agent(known, &own_agent_id(known), if name.is_empty() { program } else { name }, line);
    if set(app, change, tx) {
        done(app, tx);
    }
}

/// A command of the user's own.
fn own(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let words = &t().common.accounts.agents;
    let offers = &app.agents.offers;
    let parsed = parse_custom_command(&offers.command.text);
    let error = parsed.as_ref().err().filter(|_| !js::trim(&offers.command.text).is_empty()).map(|error| command_error(*error));
    let label = |words: &str| text(words.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(19.5)).color(theme.colors.text).a11y_hidden();
    let name = Field::new("own-name", words.name, &offers.name)
        .placeholder(words.name_placeholder)
        .tall()
        .on_edit(|app: &mut Snowkite| &mut app.agents.offers.name)
        .on_change(|app: &mut Snowkite, _| hold(&mut app.agents.offers.name, MAX_NAME))
        .on_submit(add_own);
    let command = Field::new("own-command", words.command, &offers.command)
        .placeholder(words.command_placeholder)
        .code()
        .tall()
        .on_edit(|app: &mut Snowkite| &mut app.agents.offers.command)
        .on_change(|app: &mut Snowkite, _| hold(&mut app.agents.offers.command, MAX_CUSTOM_COMMAND))
        .on_submit(add_own);
    let note = muted(error.unwrap_or(words.command_hint), NOTE, theme).key("own-note");
    let note = if error.is_some() { note.role("alert") } else { note };
    let add = Button::new("own-add", words.add).tone(Tone::Primary).disabled(parsed.is_err()).on_press(add_own).build(theme);
    stack(16.0)
        .child(muted(words.own_text, NOTE, theme))
        .child(stack(4.0).child(label(words.name)).child(name.build(theme)))
        .child(stack(4.0).child(label(words.command)).child(command.build(theme)))
        .child(note)
        .child(actions(vec![back(theme), add]))
}
