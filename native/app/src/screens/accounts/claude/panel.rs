//! The section of the settings: the row of each account in the list, what happens at a limit, and the account of the
//! automations.

use rune::{Cx, El, Key, KeyEvent, LiveRegion, Tx, col, row, text};
use snowkite_core::help::format::capitalized;
use snowkite_core::protocol::{AccountInfo, ClientMessage, LoginStep, Preferences};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::state::accounts::agents::agent_default;
use snowkite_core::state::accounts::spend::{amount_text, uncounted_text};
use snowkite_core::words::t;

use super::menu::{self, Kind};
use super::{AccountField, account_field, keep, read, sign_in_button, tell, usage};
use crate::kit::{Button, Field, icon_button, switch};
use crate::screens::accounts::roster::{self, Entry};
use crate::screens::settings::main::look;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MAX_NAME: usize = 40;

/// How an account is named in a key.
pub fn row_key(id: &str) -> String {
    format!("account-{}", read::stored(id))
}

/// Whether new sessions start on it, and not on an agent.
pub fn is_default(app: &Snowkite, id: &str) -> bool {
    agent_default(read::preferences(app), &app.state.store.home(None).worker_status).is_none() && id == read::default_account(app)
}

/// A few words after a name, in red for what warns.
pub fn tag(words: &str, warns: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let (ink, ground) = if warns { (c.error, c.error_soft) } else { (c.text, c.accent_soft) };
    row().px(8.0).py(1.0).radius(sizes::RADIUS_SM).fill(ground).child(text(words.to_owned()).font(sizes::LABEL).color(ink).truncate())
}

/// The accounts and the agents, and what happens at a limit.
pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    col().w_full().child(roster::list(app, cx)).children(at_limit(app, cx.window_width() <= look::PHONE))
}

/// An account, as a row of the list.
pub fn entry(app: &Snowkite, account: &AccountInfo, cx: &mut Cx<Snowkite>) -> Entry {
    let theme = &app.look.theme;
    let words = &t().common.accounts;
    let key = row_key(&account.id);
    let name = read::name(account);
    let known = &account.claude;
    let signed_out = account.api.is_none() && account.needs_sign_in();
    let now = read::now();
    let usage = if account.api.is_none() && !signed_out { read::usage_of(account, now) } else { None };

    let sessions = app.state.sessions().iter().filter(|session| session.machine.is_none() && session.account.as_deref().unwrap_or_default() == account.id).count();
    let sessions = (sessions > 0).then(|| (words.sessions)(sessions as f64));
    let hint: Vec<String> = match &account.api {
        Some(api) => {
            let paid = if super::api::is_free(&api.provider) { words.on_this_computer } else { words.pay_as_you_go };
            [if known.logged_in { words.kinds.api } else { words.no_key }, paid].map(str::to_owned).into_iter().chain(sessions).collect()
        }
        None if known.busy == Some(LoginStep::Login) => vec![words.signing_in.to_owned()],
        None if account.expired => known.email.clone().filter(|email| !email.is_empty()).into_iter().chain([words.expired_hint.to_owned()]).collect(),
        None if known.logged_in => {
            let plan = known.plan.as_deref().filter(|plan| !plan.is_empty()).map(|plan| (words.plan)(&capitalized(plan)));
            plan.into_iter().chain(known.email.clone().filter(|email| !email.is_empty())).chain(sessions).collect()
        }
        None => vec![words.signed_out.to_owned()],
    };
    let alert = |words: String| text(words).font(sizes::SMALL).color(theme.colors.error).wrap_anywhere().w_full().role("status").live_region(LiveRegion::Polite);
    let mut meta = vec![roster::meta(&hint.join(" · "), theme)];
    meta.extend([known.failed.clone().filter(|why| !why.is_empty()), uncounted_text(account)].into_iter().flatten().map(alert));

    let title = if app.claude.renaming.as_deref() == Some(&account.id) {
        rename_field(app, &account.id)
    } else {
        let near = usage.is_some_and(|(five, longer)| five.unwrap_or(0.0).max(longer.unwrap_or(0.0)) >= 90.0);
        let default = (is_default(app, &account.id) && known.logged_in).then(|| tag(words.is_default, false, theme));
        roster::title(name, default.into_iter().chain(near.then(|| tag(words.near_limit, true, theme))).collect(), theme)
    };

    let used = usage::account_row(account, false, now, theme);
    let faint = |words: String| text(words).font(sizes::SMALL).color(theme.colors.text_faint).wrap();
    let note = if signed_out {
        Some(sign_in_button(app, &account.id, &format!("{key}-sign-in"), true, cx))
    } else if account.api.as_ref().is_some_and(|api| api.budget == 0.0 || !known.logged_in) {
        Some(faint(amount_text(account)))
    } else {
        (account.api.is_none() && usage.is_none()).then(|| faint(words.no_usage_short.to_owned()))
    };

    let trigger = format!("{key}-more");
    let open = menu::is_open(app, &trigger, cx.window_key());
    let kind = Kind::Actions { id: account.id.clone(), removing: false };
    let more = icon_button(trigger.clone(), (words.more)(name), icons::more()).on_press(move |app: &mut Snowkite, tx: &mut Tx| menu::toggle(app, &trigger, kind.clone(), tx));
    Entry {
        badge: read::account_badge(account, 36.0, theme),
        name: name.to_owned(),
        title,
        meta,
        used,
        note,
        menu: more.build(theme).expanded(open),
        under: read::moved(account).then(|| moved(account, &key, theme)),
        key,
    }
}

/// Signed in as another email: nothing runs on it until the user says that it is meant.
fn moved(account: &AccountInfo, key: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().common.accounts;
    let why = (words.moved)(account.pinned_email.as_deref().unwrap_or_default(), account.claude.email.as_deref().unwrap_or_default());
    let message = ClientMessage::ConfirmAccount { id: account.id.clone() };
    let yes = Button::new(format!("{key}-confirm"), words.confirm_moved).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &message, tx);
    });
    let note = row().w_full().px(12.0).py(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).fill(c.error.alpha(0.12)).role("alert");
    note.child(text(why).font(sizes::SMALL).color(c.error).wrap_anywhere().grow(1.0).min_w(0.0)).child(yes.build(theme))
}

pub fn rename(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(account) = read::find(app, id) else { return };
    let name = account.name.clone();
    app.claude.rename.replace_text(&name);
    app.claude.renaming = Some(id.to_owned());
    tx.focus_when_shown("account-rename", true);
}

fn rename_field(app: &Snowkite, id: &str) -> El {
    let words = &t().common.accounts;
    let field = Field::new("account-rename", words.name, &app.claude.rename).placeholder(if id.is_empty() { words.main } else { words.name_placeholder });
    let field =
        field.on_edit(|app: &mut Snowkite| &mut app.claude.rename).on_change(|app: &mut Snowkite, _| cut(&mut app.claude.rename, MAX_NAME)).on_submit(renamed).on_blur(renamed);
    let field = field.on_key(|app: &mut Snowkite, event: &KeyEvent, _| {
        let gives_up = event.key == Key::Escape && app.claude.rename.preedit().is_none();
        if gives_up {
            app.claude.renaming = None;
        }
        gives_up
    });
    col().w_full().max_w(224.0).child(field.build(&app.look.theme))
}

/// A field that takes `most` characters, as the page counts them.
pub fn cut(edit: &mut rune::TextEdit, most: usize) {
    if edit.preedit().is_none() && js::len(&edit.text) > most {
        edit.replace_text(js::head(&edit.text, most));
    }
}

/// Keeps the name typed; an empty one only for the account of this computer, which then has its own words. What cannot
/// leave stays in its field.
fn renamed(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = app.claude.renaming.clone() else { return };
    let name = js::trim(&app.claude.rename.text).to_owned();
    let changes = (!name.is_empty() || id.is_empty()) && read::find(app, &id).is_some_and(|account| account.name != name);
    if !changes || tell(app, &ClientMessage::RenameAccount { id, name }, tx) {
        app.claude.renaming = None;
    }
}

fn at_limit(app: &Snowkite, phone: bool) -> Option<El> {
    let theme = &app.look.theme;
    let words = &t().common.accounts;
    let preferences = read::preferences(app);
    let several = app.state.accounts.accounts().len() > 1;
    let ready = agent_clis(preferences.agents.as_deref().unwrap_or_default()).iter().any(|cli| read::is_ready(app, cli));
    let setting = |id: &str, title: &str, hint: &str, control: El| look::Row::new(id, title).hint(hint, theme).control(control);
    let mut rows = vec![];
    if several {
        let on = preferences.account_fallback != Some(false);
        let change = |app: &mut Snowkite, on, tx: &mut Tx| {
            keep(app, Preferences { account_fallback: Some(on), ..Preferences::default() }, tx);
        };
        rows.push(
            setting("accountFallback", words.fallback, words.fallback_hint, switch("account-fallback", words.fallback, on).on_change(change).build(theme))
                .beside()
                .build(theme, phone, false),
        );
    }
    if ready {
        let words = &words.agents;
        let on = preferences.provider_fallback == Some(true);
        let choice = switch("provider-fallback", words.at_limit, on).on_change(|app: &mut Snowkite, on, tx| {
            keep(app, Preferences { provider_fallback: Some(on), ..Preferences::default() }, tx);
        });
        rows.push(setting("providerFallback", words.at_limit, words.at_limit_hint, choice.build(theme)).beside().build(theme, phone, false));
    }
    (!rows.is_empty()).then(|| look::group("atLimit", Some(words.at_limit), look::rows(rows, theme, phone), false, theme, phone))
}

/// The account of the automations, with more than one to choose from.
pub fn automations(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if app.state.accounts.accounts().len() < 2 {
        return None;
    }
    let (theme, words) = (&app.look.theme, &t().common.accounts);
    let phone = cx.window_width() <= look::PHONE;
    let value = read::preferences(app).automata_account.clone().unwrap_or_default();
    let field = AccountField { key: "automata-account".into(), value, inherit: Some(words.automata_default.to_owned()), heading: words.automata.to_owned() };
    let pick = |app: &mut Snowkite, id: &str, tx: &mut Tx| {
        keep(app, Preferences { automata_account: Some(id.to_owned()), ..Preferences::default() }, tx);
    };
    let field = account_field(app, field, pick, cx);
    let field = if phone { col().w_full().child(field) } else { col().w(look::CONTROL).child(field) };
    Some(look::Row::new("automataAccount", words.automata).hint(words.automata_hint, theme).control(field).build(theme, phone, false))
}
