//! The three menus of the accounts, one open at a time, drawn over the window beside their button: the switch of the
//! header with what each account used, the choice of one, and what is done to one.

use std::rc::Rc;

use rune::{Align, Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, Side, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::capitalized;
use snowkite_core::protocol::{AccountColor, AccountInfo, ClientMessage, LoginStep, Preferences};
use snowkite_core::rules::providers::account_relay;
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::spend::spent_text;
use snowkite_core::state::accounts::windows::{live_limits, shortest_limit};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::t;

use super::usage::{self, UsageRow};
use super::{AccountField, dialog, keep, panel, read, relay, tell};
use crate::kit::over::over;
use crate::screens::accounts::roster;
use crate::screens::menus::{Action, cli_badge};
use crate::screens::shared::marks::{live_quota, quota_ring};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Theme, sizes};
use crate::{MAIN, Snowkite, icons};

pub const SWITCHER: &str = "account-switcher";
const USAGE_MENU: &str = "accounts-usage-menu";

pub type Pick = Rc<dyn Fn(&mut Snowkite, &str, &mut Tx)>;

#[derive(Clone)]
pub enum Kind {
    Usage,
    Field(Rc<(AccountField, Pick)>),
    /// what is done to an account
    Actions {
        id: String,
    },
}

/// The one that is open. That of the header is open when the desk says so: a shortcut opens it too.
pub struct Open {
    window: Option<String>,
    /// its button has the keyboard back once it closes
    trigger: String,
    kind: Kind,
}

/// What a menu is drawn from: its rows, and the keys of those the arrows go through.
struct Sheet {
    key: String,
    name: String,
    width: f32,
    body: El,
    stops: Vec<String>,
    first: Option<String>,
    /// beside the row it is about
    card: Option<El>,
}

pub fn is_main(window: Option<&str>) -> bool {
    window.is_none_or(|key| key == MAIN)
}

pub fn is_open(app: &Snowkite, trigger: &str, window: Option<&str>) -> bool {
    if trigger == SWITCHER {
        return app.state.desk.ui().usage_open && is_main(window);
    }
    app.claude.menu.as_ref().is_some_and(|open| open.trigger == trigger && open.window.as_deref() == window)
}

pub fn toggle(app: &mut Snowkite, trigger: &str, kind: Kind, tx: &mut Tx) {
    if is_open(app, trigger, tx.window_key()) {
        return close(app, tx);
    }
    close(app, tx);
    if matches!(kind, Kind::Usage) {
        app.act(tx, |desk| desk.open_usage(true));
    } else {
        app.claude.menu = Some(Open { window: tx.window_key().map(str::to_owned), trigger: trigger.to_owned(), kind });
    }
    let first = sheet(app, tx.window_key()).and_then(|(_, sheet)| sheet.first.or_else(|| sheet.stops.first().cloned()));
    if let Some(first) = first {
        tx.focus_when_shown(first, false);
    }
}

pub fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.claude.menu = None;
    app.claude.pointed = None;
    if app.state.desk.ui().usage_open {
        app.act(tx, |desk| desk.open_usage(false));
    }
}

/// Closes it from the keyboard, or once something was picked.
fn leave(app: &mut Snowkite, ring: bool, tx: &mut Tx) {
    let trigger = app.claude.menu.as_ref().map_or(SWITCHER, |open| &open.trigger).to_owned();
    close(app, tx);
    tx.return_focus(trigger, ring);
}

/// What it is about is gone: it does not open again with it.
pub fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let gone = app.claude.menu.as_ref().is_some_and(|open| matches!(&open.kind, Kind::Actions { id, .. } if read::find(app, id).is_none()));
    if gone {
        close(app, tx);
    }
}

fn sheet(app: &Snowkite, window: Option<&str>) -> Option<(String, Sheet)> {
    if let Some(open) = app.claude.menu.as_ref().filter(|open| open.window.as_deref() == window) {
        let sheet = match &open.kind {
            Kind::Usage => return None,
            Kind::Field(field) => choices(app, &field.0, &field.1),
            Kind::Actions { id } => actions(app, read::find(app, id)?),
        };
        return Some((open.trigger.clone(), sheet));
    }
    (is_open(app, SWITCHER, window) && super::several(app)).then(|| (SWITCHER.to_owned(), used(app)))
}

pub fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (trigger, sheet) = sheet(app, cx.window_key())?;
    // its button went with the screen it was in
    cx.layout_size(&trigger)?;
    let theme = &app.look.theme;
    let header = trigger == SWITCHER;
    let stops = sheet.stops;
    let close_from_keys = |app: &mut Snowkite, tx: &mut Tx| leave(app, true, tx);
    let mut panel = surface(theme).key(sheet.key.clone()).role("menu").label(sheet.name).w(sheet.width).max_w(cx.window_width() - 16.0);
    panel = if header { panel.anchored_fit(trigger.clone(), Side::Right, Align::End, 8.0) } else { panel.anchored_fit(trigger.clone(), Side::Bottom, Align::End, 4.0) };
    panel = panel.anchored_round().focus_return(trigger.clone()).chain_on_escape(close_from_keys).transition(Transition::opacity());
    panel = panel.chain_on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| arrows(app, &stops, event, tx));
    panel = panel.child(sheet.body).child(outside(&trigger, &sheet.key));
    let mut layer = vec![panel];
    layer.extend(sheet.card);
    Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
}

fn arrows(app: &mut Snowkite, stops: &[String], event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Tab {
        leave(app, true, tx);
        return true;
    }
    let at = stops.iter().position(|stop| tx.focus_within(stop));
    let to = match event.key {
        Key::Down | Key::Right => at.map_or(0, |at| (at + 1) % stops.len()),
        Key::Up | Key::Left => at.map_or(stops.len() - 1, |at| (at + stops.len() - 1) % stops.len()),
        Key::Home => 0,
        Key::End => stops.len() - 1,
        _ => return false,
    };
    app.claude.pointed = stops[to].starts_with(usage::ROW).then(|| stops[to].clone());
    tx.focus(stops[to].clone(), true);
    true
}

/// A press anywhere else closes it, and goes to what it was made on.
fn outside(trigger: &str, key: &str) -> El {
    let inside = [trigger.to_owned(), key.to_owned()];
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().on_any_press(move |_: &mut Snowkite, _, point, tx: &mut Tx| {
        let inside = inside.clone();
        tx.elements_at(point.window_x, point.window_y, move |app: &mut Snowkite, stack, tx| {
            if !stack.iter().any(|one| one.key().is_some_and(|key| inside.iter().any(|inside| inside == key))) {
                close(app, tx);
            }
        });
    })
}

fn surface(theme: &Theme) -> El {
    let c = &theme.colors;
    theme.menu.iter().fold(col().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line), |ground, shadow| ground.box_shadow(*shadow))
}

/// A row to press. `radio`: one of several, chosen or not.
fn pressed(body: El, name: &str, radio: Option<bool>, disabled: bool, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let body = if disabled { body } else { body.cursor(Cursor::Pointer) };
    let button = headless::Button::new(body).label(name).aria_disabled(disabled).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if !disabled {
            press(app, tx);
        }
    });
    match radio {
        Some(on) => button.build().role("menuitemradio").checked(on),
        None => button.build().role("menuitem"),
    }
}

fn line(theme: &Theme) -> El {
    el().w_full().h(1.0).fill(theme.colors.border)
}

fn manage(app: &mut Snowkite, section: SettingsSection, tx: &mut Tx) {
    close(app, tx);
    app.act(tx, |desk| desk.open_settings(true, Some(section), None));
}

// the header's

fn used(app: &Snowkite) -> Sheet {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let rows = usage::rows(app);
    let mut stops: Vec<String> = rows.iter().map(|row| row.key.clone()).collect();
    let first = rows.iter().find(|row| row.checked).map(|row| row.key.clone());
    let head = |words: String, width: f32| row().w(width).justify_end().child(text(words).font(sizes::CAPTION).color(c.text_muted)).a11y_hidden();
    let title = text(words.heading).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let title = row().w_full().h(34.0).pt(4.0).px(16.0).gap(8.0).items_center().child(title).child(head(words.five_hour.to_owned(), 32.0));
    let title = title.child(head(capitalized(words.week), 56.0)).child(el().w(14.0));
    // six and a half: the half says that there is more
    let list = col().w_full().px(8.0).gap(2.0).max_h(6.5 * 38.0).scroll(ScrollSpec::default()).scroll_edge_fade(24.0);
    let list = list.children(rows.iter().map(|row| usage_row(row, theme)));
    let link = |key: &str, icon: El, name: &str, section: SettingsSection| {
        let body = row().key(key.to_owned()).w_full().h(sizes::HEIGHT).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_2).focus_ring(2.0, -2.0, c.focus);
        let body = body.child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(text(name.to_owned()).font(sizes::SMALL).color(c.text_secondary).a11y_hidden());
        pressed(body, name, None, false, move |app, tx| manage(app, section, tx))
    };
    let links = col().w_full().px(8.0).gap(2.0).child(link("usage-details", icons::chart(), words.detailed_usage, SettingsSection::Usage)).child(link(
        "usage-manage",
        icons::settings(),
        words.manage,
        SettingsSection::Accounts,
    ));
    stops.extend(["usage-details", "usage-manage"].map(str::to_owned));
    let body = col().w_full().pb(8.0).child(title).child(list).child(row().w_full().px(8.0).py(6.0).child(line(theme))).child(links);
    let card = app.claude.pointed.as_ref().and_then(|key| rows.iter().find(|row| row.key == *key)).map(|row| usage::card(row, theme));
    Sheet { key: USAGE_MENU.into(), name: words.heading.into(), width: 352.0, body, stops, first, card }
}

fn usage_row(used: &UsageRow, theme: &Theme) -> El {
    let c = &theme.colors;
    let key = &used.key;
    let ink = if used.disabled { c.text_muted } else { c.text };
    let font = TextStyle::new(sizes::TEXT_SM, if used.disabled { sizes::REGULAR } else { sizes::MEDIUM });
    let mark = used.uncounted.map(|mark| text(mark).font(sizes::CAPTION.lh(14.0)).color(c.permission).truncate().w_full());
    let name = col().key(format!("{key}-name")).grow(1.0).min_w(80.0).child(text(used.name.clone()).font(font).color(ink).truncate().w_full()).children(mark).a11y_hidden();
    let check = el().size(sizes::ICON_SM, sizes::ICON_SM).children(used.checked.then(|| icons::sized(icons::check(), sizes::ICON_SM).color(c.text)));
    let badge = if used.disabled { used.badge.clone().opacity(0.45) } else { used.badge.clone() };
    let mut body = row().key(key.clone()).w_full().h(36.0).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    body = if used.checked { body.fill(c.panel_active) } else { body };
    body = if used.disabled { body } else { body.hover_fill(c.tint_3) };
    body = body.child(badge).child(name).child(usage::amounts(used, theme)).child(check);
    let (picked, hovered) = (used.choice.clone(), key.clone());
    pressed(body, &used.said, Some(used.checked), used.disabled, move |app, tx| {
        leave(app, false, tx);
        let changed = match &picked {
            usage::Choice::Agent(cli) => Preferences { default_provider: Some(cli.clone()), ..Preferences::default() },
            usage::Choice::Account(id) => {
                let agent = read::preferences(app).default_provider.as_deref().is_some_and(|wanted| wanted != "claude");
                Preferences { default_account: Some(id.clone()), default_provider: agent.then(|| "claude".to_owned()), ..Preferences::default() }
            }
        };
        keep(app, changed, tx);
    })
    .on_hover_change(move |app: &mut Snowkite, inside, _| {
        if inside {
            app.claude.pointed = Some(hovered.clone());
        } else if app.claude.pointed.as_ref() == Some(&hovered) {
            app.claude.pointed = None;
        }
    })
}

// a choice of one

fn choices(app: &Snowkite, field: &AccountField, pick: &Pick) -> Sheet {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let key = &field.key;
    let current = field.current(app);
    let mut stops = vec![];
    let mut item = |id: &str, badge: El, name: &str, said: &str, ring: Option<El>, on: bool, disabled: bool, value: String| {
        let stop = format!("{key}-item-{id}");
        if !disabled {
            stops.push(stop.clone());
        }
        let fade = |one: El| if disabled { one.opacity(0.5) } else { one };
        let about = (!said.is_empty()).then(|| text(said.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap_anywhere().w_full());
        let label = col().grow(1.0).min_w(0.0).child(fade(text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().w_full()));
        let mut body = row().key(stop).w_full().padding(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
        body = if on { body.fill(c.panel_active) } else { body };
        body = if disabled { body } else { body.hover_fill(c.tint_3) };
        body = body.child(fade(badge)).child(label.children(about).a11y_hidden()).children(ring).children(on.then(|| icons::sized(icons::check(), sizes::ICON_MD).color(c.text)));
        let pick = pick.clone();
        pressed(body, &[name, said].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", "), Some(on), disabled, move |app, tx| {
            leave(app, false, tx);
            pick(app, &value, tx);
        })
    };
    let mut body = col().w_full().padding(8.0).gap(2.0).scroll(ScrollSpec::default());
    body = body.child(text(field.heading.clone()).font(sizes::SMALL).color(c.text_muted).px(8.0).pt(4.0).pb(8.0));
    let mut first = None;
    if let Some(inherit) = &field.inherit {
        let on = current.is_none();
        first = on.then(|| format!("{key}-item-inherit"));
        body = body.child(item("inherit", inherit_badge(24.0, theme), inherit, "", None, on, false, String::new()));
    }
    for account in read::default_first(app) {
        let on = current.is_some_and(|current| current.id == account.id);
        let id = read::stored(&account.id);
        if on {
            first = Some(format!("{key}-item-{id}"));
        }
        let ring = account.quota.as_ref().and_then(|quota| {
            let (five, longer) = read::windows_of(&live_quota(quota, read::now()));
            let window = five.or(longer)?;
            Some(quota_ring(&format!("{key}-ring-{id}"), &window.name, window.utilization, None, theme))
        });
        let disabled = account.needs_sign_in();
        let value = if field.inherit.is_some() { id.to_owned() } else { account.id.clone() };
        body = body.child(item(id, read::account_badge(account, 24.0, theme), read::name(account), &about(account), ring, on, disabled, value));
    }
    let link = format!("{key}-manage");
    stops.push(link.clone());
    let manages = row().key(link).w_full().padding(8.0).radius(sizes::RADIUS_MD).hover_fill(c.tint_2).focus_ring(2.0, -2.0, c.focus);
    let manages = manages.child(text(words.manage).font(sizes::BODY).color(c.text_muted).a11y_hidden());
    body = body.child(row().w_full().px(8.0).py(4.0).child(line(theme)));
    body = body.child(pressed(manages, words.manage, None, false, |app, tx| manage(app, SettingsSection::Accounts, tx)));
    let first = first.filter(|first| stops.contains(first));
    Sheet { key: format!("{key}-menu"), name: field.heading.clone(), width: 288.0, body, stops, first, card: None }
}

/// The plan and the email of an account, or what its key spent.
fn about(account: &AccountInfo) -> String {
    let words = &t().common.accounts;
    if read::moved(account) {
        return words.moved_short.to_owned();
    }
    if account.expired {
        return words.expired.to_owned();
    }
    if let Some(api) = &account.api {
        let provider = words.providers.get(api.provider.as_str()).filter(|provider| *provider != read::name(account));
        return provider.map(str::to_owned).into_iter().chain([spent_text(account)]).collect::<Vec<_>>().join(" · ");
    }
    if account.claude.logged_in { known(account) } else { words.signed_out.to_owned() }
}

pub fn known(account: &AccountInfo) -> String {
    [&account.claude.plan, &account.claude.email].into_iter().flatten().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(" · ")
}

pub fn inherit_badge(size: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    el().size(size, size).center().radius(size / 2.0).fill(c.tint_2).child(icons::sized(icons::its_me(), (size * 0.6).round()).color(c.text_muted)).a11y_hidden()
}

/// The button of a choice, in a form or a setting.
pub fn field_button(app: &Snowkite, field: AccountField, pick: Pick, cx: &mut Cx<Snowkite>) -> El {
    let accounts = app.state.accounts.accounts();
    if accounts.len() < 2 {
        return el();
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let current = field.current(app);
    let name = current.map_or_else(|| field.inherit.clone().unwrap_or_default(), |account| read::name(account).to_owned());
    let signed_out = current.and_then(read::signed_out);
    let badge = current.map_or_else(|| inherit_badge(20.0, theme), |account| signed_in_mark(read::account_badge(account, 20.0, theme), signed_out.is_some(), theme));
    let mut said = format!("{}: {name}", field.heading);
    if let Some(why) = signed_out {
        said = format!("{said} · {why}");
    }
    let trigger = format!("{}-trigger", field.key);
    let open = is_open(app, &trigger, cx.window_key());
    let shown = text(name).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let body = row().key(trigger.clone()).w_full().h(sizes::CONTROL).pl(4.0).pr(12.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).fill(c.field);
    let body = body.border(1.0, if open { c.text_muted } else { c.line }).focus_ring(2.0, 2.0, c.focus).cursor(Cursor::Pointer).help(said.clone());
    let body = body.child(badge).child(shown).child(icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted));
    let kind = Kind::Field(Rc::new((field, pick)));
    let button = headless::Button::new(body).label(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| toggle(app, &trigger, kind.clone(), tx));
    button.build().expanded(open)
}

/// `badge` with the red dot of an account signed out.
pub fn signed_in_mark(badge: El, signed_out: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let dot = || el().size(8.0, 8.0).radius(4.0).fill(c.error).border(2.0, c.nav).pin(None, None, Some(-1.0), Some(-1.0));
    el().child(badge).children(signed_out.then(dot)).a11y_hidden()
}

// what is done to one

pub const COLORS: [AccountColor; 6] = [AccountColor::Orange, AccountColor::Green, AccountColor::Violet, AccountColor::Pink, AccountColor::Teal, AccountColor::Sand];

fn actions(app: &Snowkite, account: &AccountInfo) -> Sheet {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let own = &t().settings.prefs.rows.account;
    let (id, main) = (account.id.clone(), account.id.is_empty());
    let key = panel::row_key(&id);
    let mut stops: Vec<String> = vec![];
    let mut item = |name: &str, icon: El, said: &str, danger: bool, disabled: bool, press: Action| {
        let stop = format!("{key}-{name}");
        if !disabled {
            stops.push(stop.clone());
        }
        let ink = if danger { c.error } else { c.text };
        let body = row().key(stop).w_full().min_h(sizes::HEIGHT).px(8.0).py(4.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).focus_ring(2.0, -2.0, c.focus);
        let body = if disabled { body.opacity(0.4) } else { body.hover_fill(c.tint_2).focus_fill(c.tint_2) };
        let body = body.child(icons::sized(icon, sizes::ICON_SM).color(if danger { c.error } else { c.text_muted }));
        pressed(body.child(text(said.to_owned()).font(sizes::SMALL).color(ink).a11y_hidden()), said, None, disabled, move |app, tx| press(app, tx))
    };
    let mut rows = vec![];
    let sends = |message: ClientMessage| -> Action {
        Rc::new(move |app, tx| {
            leave(app, false, tx);
            tell(app, &message, tx);
        })
    };
    if !account.needs_sign_in() && !panel::is_default(app, &id) {
        let default = id.clone();
        rows.push(item(
            "default",
            icons::star(),
            words.make_default,
            false,
            false,
            Rc::new(move |app, tx| {
                leave(app, false, tx);
                keep(app, Preferences { default_account: Some(default.clone()), default_provider: Some("claude".into()), ..Preferences::default() }, tx);
            }),
        ));
    }
    let renamed = id.clone();
    rows.push(item(
        "rename",
        icons::pencil(),
        words.rename,
        false,
        false,
        Rc::new(move |app, tx| {
            close(app, tx);
            panel::rename(app, &renamed, tx);
        }),
    ));
    // the colours of an account go after its places
    let mut at = rows.len();
    let relay = account_relay(&id);
    if let Some(standing) = roster::standing(app, &relay).filter(|standing| standing.up || standing.down) {
        for (key, icon, said, can, by) in
            [("up", icons::chevron_up(), words.agents.move_up, standing.up, -1), ("down", icons::chevron_down(), words.agents.move_down, standing.down, 1)]
        {
            let moved = relay.clone();
            let press: Action = Rc::new(move |app, tx| {
                leave(app, true, tx);
                relay::step(app, &moved, by, tx);
            });
            rows.push(item(key, icon, said, false, !can, press));
        }
        at = rows.len();
    }
    if account.api.is_some() {
        let edited = id.clone();
        rows.push(item(
            "edit",
            icons::key(),
            words.edit,
            false,
            false,
            Rc::new(move |app, tx| {
                close(app, tx);
                dialog::edit(app, &edited);
            }),
        ));
    }
    if main && let Some(claude) = app.state.accounts.claude() {
        let said = match (&claude.busy, claude.logged_in) {
            (Some(LoginStep::Login), _) => own.waiting,
            (_, true) if !account.needs_sign_in() => own.switch,
            _ => own.login,
        };
        rows.push(item("login", icons::login(), said, false, claude.busy.is_some(), sends(ClientMessage::ClaudeLogin)));
        if claude.logged_in {
            rows.push(item(
                "logout",
                icons::logout(),
                own.logout,
                false,
                claude.busy.is_some(),
                Rc::new(|app, tx| {
                    leave(app, false, tx);
                    app.claude.leaving = true;
                }),
            ));
        }
    }
    let busy = account.claude.busy.is_some();
    if !main {
        if account.api.is_none() {
            let said = if account.claude.logged_in { words.sign_in_again } else { words.login };
            rows.push(item("login", icons::login(), said, false, false, sends(ClientMessage::AccountLogin { id: id.clone() })));
        }
        let ask = Ask::new((t().common.sure.remove)(read::name(account)), t().common.sure.remove_yes).said(t().common.sure.account);
        let gone = id.clone();
        let press: Action = Rc::new(move |app, tx| {
            leave(app, false, tx);
            let id = gone.clone();
            sure::ask(
                app,
                ask.clone(),
                move |app, tx| {
                    app.act(tx, |desk| desk.send(&ClientMessage::RemoveAccount { id: id.clone() }));
                },
                tx,
            );
        });
        let remove = item("remove", icons::remove(), words.remove, true, busy, press);
        rows.push(remove);
    }
    if account.api.is_none() {
        let own = account.color.as_ref().unwrap_or(&AccountColor::Orange);
        let after = stops.iter().rposition(|stop| ["-rename", "-up", "-down"].iter().any(|end| stop.ends_with(end))).map_or(stops.len(), |at| at + 1);
        stops.splice(after..after, COLORS.iter().map(|color| format!("{key}-color-{}", color.as_str())));
        let dots = COLORS.iter().map(|color| color_dot(&key, &id, color, color == own, theme));
        let line = row().w_full().h(sizes::HEIGHT).px(8.0).gap(4.0).items_center().role("group").label(words.color);
        rows.insert(at, line.child(text(words.color).font(sizes::SMALL).color(c.text_muted).grow(1.0)).children(dots));
    }
    let name = (words.more)(read::name(account));
    Sheet { key: format!("{key}-menu"), name, width: 224.0, body: col().w_full().padding(4.0).children(rows), stops, first: None, card: None }
}

fn color_dot(key: &str, id: &str, color: &AccountColor, on: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = t().common.accounts.colors.get(color.as_str()).unwrap_or_default();
    let ink = read::account_color(Some(color), theme);
    let dot = el().size(12.0, 12.0).radius(6.0).fill(ink);
    let ring = el().size(19.0, 19.0).center().radius(9.5).border(1.5, if on { ink } else { Color::TRANSPARENT }).child(dot);
    let body = el().key(format!("{key}-color-{}", color.as_str())).size(22.0, 22.0).center().radius(11.0).hover_fill(c.tint_3).focus_ring(2.0, 0.0, c.focus).help(name).child(ring);
    let message = ClientMessage::AccountColor { id: id.to_owned(), color: color.clone() };
    pressed(body, name, Some(on), false, move |app, tx| {
        tell(app, &message, tx);
    })
}

/// The button of the rail: the account in use, in the ring of what it used.
pub fn header_button(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let now = read::now();
    let mut said = vec![];
    let mark = if let Some(cli) = super::agent_in_use(app) {
        said.push((words.button)(&agent_name(&cli, read::preferences(app))));
        let limits = app.state.store.home(None).worker_details.get(&cli).map_or_else(Vec::new, |details| live_limits(&details.limits, now));
        usage::ringed(cli_badge(&cli, false, 22.0, &theme.colors), shortest_limit(&limits).map(|limit| limit.percent / 100.0), theme)
    } else {
        let account = read::find(app, read::default_account(app)).or(app.state.accounts.accounts().first());
        account.map_or_else(el, |account| {
            said.push((words.button)(read::name(account)));
            said.extend(read::signed_out(account).map(str::to_owned));
            said.extend(read::usage_of(account, now).map(|(five, longer)| (words.usage)(five, longer)));
            let (five, longer) = account.quota.as_ref().filter(|_| account.api.is_none()).map_or((None, None), |quota| read::windows_of(&live_quota(quota, now)));
            let badge = usage::ringed(read::account_badge(account, 22.0, theme), five.or(longer).map(|window| window.utilization), theme);
            signed_in_mark(badge, account.needs_sign_in(), theme)
        })
    };
    let said = said.join(" · ");
    let open = is_open(app, SWITCHER, cx.window_key());
    let body = row().key(SWITCHER).size(sizes::HEIGHT_LARGE, sizes::HEIGHT_LARGE).center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
    let body = body.fill(if open { c.panel_selected } else { Color::TRANSPARENT }).hover_fill(c.panel_selected).focus_ring(2.0, 2.0, c.focus).help(said.clone()).child(mark);
    headless::Button::new(body).label(said).on_press(|app: &mut Snowkite, tx: &mut Tx| toggle(app, SWITCHER, Kind::Usage, tx)).build().expanded(open)
}
