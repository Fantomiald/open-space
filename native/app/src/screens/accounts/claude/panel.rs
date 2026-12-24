//! The section of the settings: each account with what it used, what happens at a limit, and who takes over.

use atrium_core::help::format::capitalized;
use atrium_core::protocol::{AccountInfo, ClientMessage, LoginStep, Preferences};
use atrium_core::rules::js;
use atrium_core::rules::providers::agent_clis;
use atrium_core::state::accounts::agents::agent_default;
use atrium_core::state::accounts::spend::{amount_text, uncounted_text};
use atrium_core::words::t;
use rune::{Cx, El, Key, KeyEvent, LiveRegion, TextStyle, Tx, col, el, row, text};

use super::menu::{self, Kind};
use super::{AccountField, account_field, keep, read, relay, tell};
use crate::kit::{Button, Choice, Field, icon_button, segmented, switch};
use crate::screens::shared::marks::account_meter;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

const MAX_NAME: usize = 40;

/// How wide the window is: under 960 points the meters go below, under 640 the lines go to the edges.
#[derive(Clone, Copy)]
pub struct RowLook {
    narrow: bool,
    phone: bool,
}

impl RowLook {
    pub fn pad(self, line: El) -> El {
        let line = line.min_h(56.0);
        if self.phone { line.px(24.0).py(12.0) } else { line.py(14.0) }
    }
}

/// How an account is named in a key.
pub fn row_key(id: &str) -> String {
    format!("account-{}", read::stored(id))
}

/// Whether new sessions start on it, and not on an agent.
pub fn is_default(app: &Atrium, id: &str) -> bool {
    agent_default(read::preferences(app), &app.state.store.home(None).worker_status).is_none() && id == read::default_account(app)
}

/// A title, and rows with a hairline between them.
pub fn group(id: &str, title: Option<&str>, rows: Vec<El>, first: bool, look: RowLook, theme: &Theme) -> El {
    let c = &theme.colors;
    let line = |color| el().w_full().h(1.0).fill(color);
    let title = title.map(|title| {
        let head = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_LG, sizes::SEMIBOLD).lh(24.0)).color(c.text).role("heading");
        let head = row().key(format!("group-{id}")).w_full().child(head);
        if look.phone { head.px(24.0).pt(24.0) } else { head.pt(if first { 32.0 } else { 40.0 }) }
    });
    let top = if title.is_none() && !look.phone { 12.0 } else { 0.0 };
    let mut body = col().w_full().children((!look.phone).then(|| line(c.tint_4)));
    for (at, one) in rows.into_iter().enumerate() {
        body = body.children((at > 0).then(|| line(if look.phone { c.border } else { c.tint_1 }))).child(one);
    }
    body = body.children(look.phone.then(|| line(c.border)));
    col().w_full().role("group").pt(top).gap(if look.phone { 4.0 } else { 12.0 }).children(title).child(body)
}

/// A few words after a name, in red for what warns.
pub fn tag(words: &str, warns: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let (ink, ground) = if warns { (c.error, c.error.alpha(0.14)) } else { (c.accent, c.accent_soft) };
    row().px(8.0).py(1.0).radius(sizes::RADIUS_SM).fill(ground).child(text(words.to_owned()).font(sizes::LABEL).color(ink))
}

/// The name of a row and what is said under it.
pub fn said(name: &str, faint: bool, tags: Vec<El>, hint: &str, more: Vec<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let font = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);
    let title = text(name.to_owned()).font(font).color(if faint { c.text_muted } else { c.text }).truncate().shrink().min_w(0.0);
    let title = row().w_full().gap(8.0).items_center().child(title).children(tags);
    said_under(title, hint, more, theme)
}

fn said_under(title: El, hint: &str, more: Vec<El>, theme: &Theme) -> El {
    let hint = text(hint.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted).wrap_anywhere().w_full();
    col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(hint).children(more)
}

pub fn panel(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let width = cx.window_width();
    let look = RowLook { narrow: width <= 960.0, phone: width <= 640.0 };
    let sorted = read::default_first(app);
    let (keys, plans): (Vec<&AccountInfo>, _) = sorted.into_iter().partition(|account| account.api.is_some());
    let rows = plans.into_iter().chain(keys).map(|account| account_row(app, account, look, cx)).collect();
    let mut all = vec![group("accounts", None, rows, true, look, theme)];
    all.extend(at_limit(app, look, cx));
    all.extend(relay::section(app, look, cx));
    col().w_full().children(all)
}

fn account_row(app: &Atrium, account: &AccountInfo, look: RowLook, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let key = row_key(&account.id);
    let name = read::name(account);
    let known = &account.claude;
    let usage = if account.api.is_none() { read::usage_of(account, read::now()) } else { None };

    let sessions = app.state.sessions().iter().filter(|session| session.account.as_deref().unwrap_or_default() == account.id).count();
    let sessions = (sessions > 0).then(|| (words.sessions)(sessions as f64));
    let hint: Vec<String> = match &account.api {
        Some(api) => {
            let paid = if super::api::is_free(&api.provider) { words.on_this_computer } else { words.pay_as_you_go };
            [if known.logged_in { words.kinds.api } else { words.no_key }, paid].map(str::to_owned).into_iter().chain(sessions).collect()
        }
        None if known.busy == Some(LoginStep::Login) => vec![words.signing_in.to_owned()],
        None if known.logged_in => {
            let plan = known.plan.as_deref().filter(|plan| !plan.is_empty()).map(|plan| (words.plan)(&capitalized(plan)));
            plan.into_iter().chain(known.email.clone().filter(|email| !email.is_empty())).chain(sessions).collect()
        }
        None => vec![words.signed_out.to_owned()],
    };
    let hint = hint.join(" · ");
    let alert = |words: String| text(words).font(sizes::SMALL).color(c.error).wrap_anywhere().w_full().role("status").live_region(LiveRegion::Polite);
    let more: Vec<El> = [known.failed.clone().filter(|why| !why.is_empty()), uncounted_text(account)].into_iter().flatten().map(alert).collect();

    let words_of = if app.claude.renaming.as_deref() == Some(&account.id) {
        said_under(rename_field(app, &account.id), &hint, more, theme)
    } else {
        let provider = account.api.as_ref().and_then(|api| words.providers.get(api.provider.as_str())).filter(|provider| *provider != name);
        let mut tags = vec![];
        tags.extend(provider.map(|provider| {
            let chip = row().px(8.0).radius(9.0).fill(c.glass_tint).border(1.0, c.border);
            chip.child(text(provider).font(sizes::LABEL).color(c.text_muted))
        }));
        tags.extend((is_default(app, &account.id) && known.logged_in).then(|| tag(words.is_default, false, theme)));
        let near = usage.is_some_and(|(five, longer)| five.unwrap_or(0.0).max(longer.unwrap_or(0.0)) >= 90.0);
        tags.extend(near.then(|| tag(words.near_limit, true, theme)));
        said(name, false, tags, &hint, more, theme)
    };

    let meters = if let Some(api) = &account.api {
        let used = (api.budget > 0.0).then(|| js::round(account.spent.unwrap_or(0.0) / api.budget * 100.0).min(100.0));
        Some(account_meter(&format!("{key}-spent"), &amount_text(account), used, used.is_none().then_some(""), false, theme))
    } else if let Some((five, longer)) = usage {
        let half = |meter: El| col().flex_basis(0.0).grow(1.0).min_w(0.0).child(meter);
        let five = half(account_meter(&format!("{key}-five"), words.five_hour, five, None, false, theme));
        Some(row().w_full().gap(16.0).child(five).child(half(account_meter(&format!("{key}-week"), words.week, longer, None, true, theme))))
    } else {
        known.logged_in.then(|| text(words.no_usage).font(sizes::SMALL).color(c.text_faint).wrap())
    };

    let trigger = format!("{key}-more");
    let open = menu::is_open(app, &trigger, cx.window_key());
    let kind = Kind::Actions { id: account.id.clone(), removing: false };
    let more = icon_button(trigger.clone(), (words.more)(name), icons::more()).on_press(move |app: &mut Atrium, tx: &mut Tx| menu::toggle(app, &trigger, kind.clone(), tx));
    let more = more.build(theme).expanded(open);

    let mut line = row().w_full().gap(16.0).items_center().child(read::account_badge(account, 36.0, theme)).child(words_of);
    if !look.narrow {
        line = line.child(col().w(304.0).children(meters.clone()));
    }
    let mut body = col().w_full().justify_center().gap(4.0).child(line.child(more));
    if look.narrow {
        body = body.children(meters.map(|meters| col().w_full().pl(52.0).pr(8.0).child(meters)));
    }
    if read::moved(account) {
        body = body.child(moved(account, &key, theme));
    }
    look.pad(body.key(key))
}

/// Signed in as another email: nothing runs on it until the user says that it is meant.
fn moved(account: &AccountInfo, key: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().common.accounts;
    let why = (words.moved)(account.pinned_email.as_deref().unwrap_or_default(), account.claude.email.as_deref().unwrap_or_default());
    let message = ClientMessage::ConfirmAccount { id: account.id.clone() };
    let yes = Button::new(format!("{key}-confirm"), words.confirm_moved).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
        tell(app, &message, tx);
    });
    let note = row().w_full().px(12.0).py(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).fill(c.error.alpha(0.12)).role("alert");
    let note = note.child(text(why).font(sizes::SMALL).color(c.error).wrap_anywhere().grow(1.0).min_w(0.0)).child(yes.build(theme));
    row().w_full().pl(52.0).child(note)
}

pub fn rename(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(account) = read::find(app, id) else { return };
    let name = account.name.clone();
    app.claude.rename.replace_text(&name);
    app.claude.renaming = Some(id.to_owned());
    tx.focus_when_shown("account-rename", true);
}

fn rename_field(app: &Atrium, id: &str) -> El {
    let words = &t().common.accounts;
    let field = Field::new("account-rename", words.name, &app.claude.rename).placeholder(if id.is_empty() { words.main } else { words.name_placeholder });
    let field = field.on_edit(|app: &mut Atrium| &mut app.claude.rename).on_change(|app: &mut Atrium, _| cut(&mut app.claude.rename, MAX_NAME)).on_submit(renamed).on_blur(renamed);
    let field = field.on_key(|app: &mut Atrium, event: &KeyEvent, _| {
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
fn renamed(app: &mut Atrium, tx: &mut Tx) {
    let Some(id) = app.claude.renaming.clone() else { return };
    let name = js::trim(&app.claude.rename.text).to_owned();
    let changes = (!name.is_empty() || id.is_empty()) && read::find(app, &id).is_some_and(|account| account.name != name);
    if !changes || tell(app, &ClientMessage::RenameAccount { id, name }, tx) {
        app.claude.renaming = None;
    }
}

fn at_limit(app: &Atrium, look: RowLook, cx: &mut Cx<Atrium>) -> Option<El> {
    let theme = &app.look.theme;
    let words = &t().common.accounts;
    let preferences = read::preferences(app);
    let several = app.state.accounts.accounts().len() > 1;
    let ready = agent_clis(preferences.agents.as_deref().unwrap_or_default()).iter().any(|cli| read::is_ready(app, cli));
    let setting = |id: &str, title: &str, hint: &str, control: El, beside: bool| {
        let body = col().key(format!("setting-{id}")).w_full().justify_center().gap(4.0);
        let said = said(title, false, vec![], hint, vec![], theme);
        look.pad(if look.phone && !beside { body.child(said).child(control) } else { body.child(row().w_full().gap(32.0).items_center().child(said).child(control)) })
    };
    let mut rows = vec![];
    if several {
        let on = preferences.account_fallback != Some(false);
        let change = |app: &mut Atrium, on, tx: &mut Tx| {
            keep(app, Preferences { account_fallback: Some(on), ..Preferences::default() }, tx);
        };
        rows.push(setting("accountFallback", words.fallback, words.fallback_hint, switch("account-fallback", words.fallback, on).on_change(change).build(theme), true));
    }
    if ready {
        let words = &words.agents;
        let on = preferences.provider_fallback == Some(true);
        let choice = segmented("provider-fallback", words.at_limit, vec![Choice::new("ask", words.ask), Choice::new("go", words.go)], Some(usize::from(on)));
        let choice = choice.on_choose(|app: &mut Atrium, at, tx| {
            keep(app, Preferences { provider_fallback: Some(at == 1), ..Preferences::default() }, tx);
        });
        rows.push(setting("providerFallback", words.at_limit, words.at_limit_hint, choice.build(theme), false));
    }
    if several {
        let value = preferences.automata_account.clone().unwrap_or_default();
        let field = AccountField { key: "automata-account".into(), value, inherit: Some(words.automata_default.to_owned()), heading: words.automata.to_owned() };
        let pick = |app: &mut Atrium, id: &str, tx: &mut Tx| {
            keep(app, Preferences { automata_account: Some(id.to_owned()), ..Preferences::default() }, tx);
        };
        let field = account_field(app, field, pick, cx);
        let field = if look.phone { col().w_full().child(field) } else { col().w(256.0).child(field) };
        rows.push(setting("automataAccount", words.automata, words.automata_hint, field, false));
    }
    (!rows.is_empty()).then(|| group("atLimit", Some(words.at_limit), rows, false, look, theme))
}
