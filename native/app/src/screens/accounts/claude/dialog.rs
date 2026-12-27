//! The dialog that adds an account or changes a key account (`src/command/AccountDialog.tsx`), and the question before
//! this computer signs out (`AccountAction.tsx`).

use rune::{Cursor, Cx, El, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::capitalized;
use snowkite_core::protocol::{ApiProvider, ClientMessage};
use snowkite_core::rules::js;
use snowkite_core::words::t;

use super::api::{self, ALIASES, PROVIDERS, Typed};
use super::panel::cut;
use super::{read, tell};
use crate::icons::marks::agent_logo;
use crate::kit::{Button, Dialog, Field, Tone};
use crate::screens::accounts::agents;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MAX_NAME: usize = 40;
const MAX_KEY: usize = 400;

#[derive(Clone, PartialEq)]
enum Step {
    /// what to add
    What,
    Subscription,
    Providers,
    /// `account`: the one that is changed, none for a new one
    Key {
        provider: ApiProvider,
        account: Option<String>,
    },
}

/// What is typed outlives the dialog by a frame, in which its fields are still asked for.
#[derive(Default)]
pub struct Adder {
    step: Option<Step>,
    name: TextEdit,
    key: TextEdit,
    url: TextEdit,
    region: TextEdit,
    models: [TextEdit; 3],
    budget: TextEdit,
    /// the models are unfolded or not, once the user said so
    more: Option<bool>,
}

impl Adder {
    #[cfg(test)]
    pub fn key_text(&self) -> &str {
        &self.key.text
    }

    fn typed<'a>(&'a self, provider: &'a ApiProvider) -> Typed<'a> {
        Typed { provider, url: &self.url.text, region: &self.region.text, models: [0, 1, 2].map(|at| self.models[at].text.as_str()), budget: &self.budget.text }
    }

    /// Whether what is typed makes an account. A new one needs its key, but on this computer.
    fn ready(&self, provider: &ApiProvider, account: Option<&String>) -> bool {
        let keyed = account.is_some() || !js::trim(&self.key.text).is_empty() || api::is_local(provider, &self.url.text);
        keyed && api::parse(&self.typed(provider)).is_ok()
    }
}

/// "Add an account" was pressed in the settings.
pub fn add(app: &mut Snowkite) {
    app.claude.adder = Adder { step: Some(Step::What), ..Adder::default() };
}

/// The dialog on a key account: its key is never sent back by the server, so never shown.
pub fn edit(app: &mut Snowkite, id: &str) {
    let Some(own) = read::find(app, id).and_then(|account| account.api.clone()) else { return };
    let models = [own.models.opus, own.models.sonnet, own.models.haiku].map(TextEdit::new);
    let budget = if own.budget > 0.0 { own.budget.to_string() } else { String::new() };
    let region = if own.region.is_empty() { api::REGION.to_owned() } else { own.region };
    let step = Step::Key { provider: own.provider, account: Some(id.to_owned()) };
    app.claude.adder = Adder { step: Some(step), url: TextEdit::new(own.url), region: TextEdit::new(region), models, budget: TextEdit::new(budget), ..Adder::default() };
}

pub fn close(app: &mut Snowkite) {
    app.claude.adder = Adder::default();
}

/// The account being changed is gone: there is nothing left to change.
pub fn follow(app: &mut Snowkite) {
    if let Some(Step::Key { account: Some(id), .. }) = &app.claude.adder.step
        && read::find(app, id).is_none()
    {
        close(app);
    }
}

fn go(app: &mut Snowkite, step: Step, tx: &mut Tx) {
    let first = match &step {
        Step::Subscription => Some("account-name"),
        Step::Key { provider, .. } => Some(if api::is_free(provider) { "account-name" } else { "account-key" }),
        _ => None,
    };
    let mut adder = Adder { ..Adder::default() };
    if let Step::Key { provider, .. } = &step {
        adder.models = api::preset_models(provider).map(TextEdit::new);
        adder.region = TextEdit::new(api::REGION);
    }
    adder.step = Some(step);
    app.claude.adder = adder;
    if let Some(first) = first {
        tx.focus_when_shown(first, true);
    }
}

pub fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if app.claude.leaving {
        return Some(sign_out(app, cx));
    }
    let step = app.claude.adder.step.as_ref()?;
    let theme = &app.look.theme;
    let words = &t().common.accounts;
    let title = match step {
        Step::Key { account: Some(id), .. } => (words.edit_title)(read::find(app, id).map_or(words.main, read::name)),
        _ => words.add_title.to_owned(),
    };
    let dialog = Dialog::new("add-account", &title).on_close(|app: &mut Snowkite, _| close(app));
    let dialog = match step {
        Step::What => dialog.child(step_body("what", [what(app, cx)])),
        Step::Subscription => {
            let named = !js::trim(&app.claude.adder.name.text).is_empty();
            let field = labelled(words.name, name_field(app, words.name_placeholder, subscribe), theme);
            let sign_in = Button::new("account-submit", words.login).tone(Tone::Primary).disabled(!named).on_press(subscribe);
            dialog.child(step_body("subscription", [field, note(words.add_hint, theme)])).actions([back(Step::What, theme), sign_in.build(theme)])
        }
        Step::Providers => dialog.child(step_body("providers", [providers(theme)])).actions([back(Step::What, theme)]),
        Step::Key { provider, account } => {
            let new = account.is_none();
            let ready = app.claude.adder.ready(provider, account.as_ref());
            let save = Button::new("account-submit", if new { words.add_api } else { words.save }).tone(Tone::Primary).disabled(!ready).on_press(submit);
            let dialog = dialog.child(step_body("key", key_form(app, provider, new)));
            dialog.actions(new.then(|| back(Step::Providers, theme)).into_iter().chain([save.build(theme)]))
        }
    };
    Some(dialog.build(theme, cx.window_size()))
}

/// Keyed by its step: what one of them has is not taken for what the next one has.
fn step_body(step: &str, all: impl IntoIterator<Item = El>) -> El {
    col().key(format!("adder-{step}")).w_full().gap(16.0).children(all)
}

fn sign_out(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.prefs.rows.account;
    let stay = Button::new("logout-stay", t().settings.prefs.update.cancel).on_press(|app: &mut Snowkite, _: &mut Tx| app.claude.leaving = false);
    let go = Button::new("logout-go", words.logout).tone(Tone::Primary).on_press(|app: &mut Snowkite, tx: &mut Tx| {
        // what cannot leave is said, and the question stays
        app.claude.leaving = !tell(app, &ClientMessage::ClaudeLogout, tx);
    });
    let why = text(words.logout_warning).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full();
    let dialog = Dialog::new("logout", words.logout_question).child(why).actions([stay.build(theme), go.build(theme).autofocus()]);
    dialog.on_close(|app: &mut Snowkite, _| app.claude.leaving = false).build(theme, cx.window_size())
}

fn back(to: Step, theme: &Theme) -> El {
    let back = Button::new("account-back", t().common.accounts.back).tone(Tone::Quiet);
    back.on_press(move |app: &mut Snowkite, tx: &mut Tx| go(app, to.clone(), tx)).build(theme)
}

/// One of the ways to go on: a mark, its name, and what it is.
fn choice(key: &str, mark: El, name: &str, about: &str, to: Step, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::SEMIBOLD)).color(c.text).wrap())
        .child(text(about.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap());
    let body = row().key(key.to_owned()).w_full().padding(12.0).gap(14.0).items_center().radius(sizes::RADIUS_MD).hover_fill(c.tint_2).focus_ring(2.0, -2.0, c.focus);
    let body = body.cursor(Cursor::Pointer).child(mark).child(words.a11y_hidden()).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted));
    let button = headless::Button::new(body).label(name.to_owned()).description(about.to_owned());
    button.on_press(move |app: &mut Snowkite, tx: &mut Tx| go(app, to.clone(), tx)).build()
}

fn tile(mark: El, theme: &Theme) -> El {
    let c = &theme.colors;
    el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(mark)
}

fn monogram(provider: &ApiProvider, theme: &Theme) -> El {
    let (ground, ink) = read::provider_ink(provider, theme);
    el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(ground).child(icons::sized(icons::provider_icon(provider.as_str()), sizes::ICON_LG).color(ink))
}

fn what(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let title = |said: &str| text(said.to_owned()).font(sizes::LABEL).color(c.text_muted).role("heading");
    let claude = tile(agent_logo("claude", sizes::ICON_LG).color(c.account_orange), theme);
    let key = tile(icons::sized(icons::key(), sizes::ICON_LG).color(c.text_secondary), theme);
    // the marks are under the titles, the ground of a choice a little outside
    let choices = col()
        .mx(-12.0)
        .gap(2.0)
        .child(choice("add-subscription", claude, words.kinds.subscription, words.kinds_text.subscription, Step::Subscription, theme))
        .child(choice("add-api", key, words.kinds.api, words.kinds_text.api, Step::Providers, theme));
    let mine = col().w_full().gap(8.0).role("region").label(words.claude).child(title(words.claude)).child(choices);
    let others = col().w_full().gap(12.0).role("region").label(words.agents.others).child(title(words.agents.others)).child(agents::catalog(app, cx));
    col().w_full().gap(16.0).child(mine).child(others)
}

fn providers(theme: &Theme) -> El {
    let words = &t().common.accounts;
    let one = |provider: &ApiProvider| {
        let id = provider.as_str();
        let to = Step::Key { provider: provider.clone(), account: None };
        let (name, about) = (words.providers.get(id).unwrap_or_default(), words.providers_text.get(id).unwrap_or_default());
        col().flex_basis(0.0).grow(1.0).min_w(0.0).child(choice(&format!("add-provider-{id}"), monogram(provider, theme), name, about, to, theme))
    };
    // two to a line, the last one alone on its own
    col().mx(-8.0).gap(2.0).children(PROVIDERS.chunks(2).map(|two| row().w_full().gap(2.0).children(two.iter().map(one))))
}

fn note(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(theme.colors.text_muted).wrap().w_full()
}

fn labelled(words: &str, field: Field, theme: &Theme) -> El {
    let label = text(words.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(theme.colors.text).a11y_hidden();
    col().w_full().gap(4.0).child(label).child(field.tall().build(theme))
}

fn name_field(app: &Snowkite, placeholder: &str, enter: fn(&mut Snowkite, &mut Tx)) -> Field {
    let field = Field::new("account-name", t().common.accounts.name, &app.claude.adder.name).placeholder(placeholder);
    field.on_edit(|app: &mut Snowkite| &mut app.claude.adder.name).on_change(|app: &mut Snowkite, _| cut(&mut app.claude.adder.name, MAX_NAME)).on_submit(enter)
}

fn key_form(app: &Snowkite, provider: &ApiProvider, new: bool) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let adder = &app.claude.adder;
    let id = provider.as_str();
    let maker = words.providers.get(id).unwrap_or_default();
    let own = *provider == ApiProvider::Custom;
    let free = api::is_free(provider);
    let mut form = vec![];
    if new {
        let said = col().grow(1.0).min_w(0.0).gap(2.0);
        let said =
            said.child(text(maker).font(TextStyle::new(sizes::TEXT_SM, sizes::SEMIBOLD)).color(c.text).wrap()).child(note(words.providers_text.get(id).unwrap_or_default(), theme));
        form.push(row().w_full().px(16.0).py(12.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).fill(c.shade_2).child(monogram(provider, theme)).child(said));
        form.push(labelled(words.name, name_field(app, maker, submit), theme));
    }
    if !free {
        let name = if *provider == ApiProvider::Bedrock { words.key_bedrock } else { words.key };
        let hint = if !new {
            words.key_kept
        } else if api::is_local(provider, &adder.url.text) {
            words.key_optional
        } else {
            words.key_where.get(id).unwrap_or_default()
        };
        let field = Field::new("account-key", name, &adder.key).placeholder(hint).secret().on_edit(|app: &mut Snowkite| &mut app.claude.adder.key);
        form.push(labelled(name, field.on_change(|app: &mut Snowkite, _| cut(&mut app.claude.adder.key, MAX_KEY)).on_submit(submit), theme));
    }
    if own {
        let field = Field::new("account-url", words.url, &adder.url).placeholder("https://").on_edit(|app: &mut Snowkite| &mut app.claude.adder.url);
        form.push(labelled(words.url, field.on_submit(submit), theme));
    }
    if !free {
        let unit = text("$").font(sizes::BODY).color(c.text_muted).a11y_hidden();
        let field = Field::new("account-budget", words.budget, &adder.budget).placeholder(words.budget_none).after(unit);
        let field = field.on_edit(|app: &mut Snowkite| &mut app.claude.adder.budget).on_submit(submit);
        form.push(labelled(words.budget, field, theme).child(note(words.budget_hint, theme)));
    }
    form.push(models(app, provider));
    form.push(note(if free { words.local_hint } else { words.api_hint }, theme));
    form
}

/// The models and the region, folded unless the account cannot do without them.
fn models(app: &Snowkite, provider: &ApiProvider) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts;
    let adder = &app.claude.adder;
    let free = api::is_free(provider);
    let open = adder.more.unwrap_or(free || *provider == ApiProvider::Custom);
    let title = if api::runs_claude(provider) { words.models_optional } else { words.models };
    let chevron = if open { icons::chevron_down() } else { icons::chevron_right() };
    let fold = row().key("account-more").gap(4.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).hover_group().focus_ring(2.0, 2.0, c.focus);
    let fold = fold.child(icons::sized(chevron, sizes::ICON_SM).color(c.text_muted));
    let fold = fold.child(text(title).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text_muted).group_color(c.text).a11y_hidden());
    let fold = headless::Button::new(fold).label(title).on_press(move |app: &mut Snowkite, _: &mut Tx| app.claude.adder.more = Some(!open)).build().expanded(open);
    let all = col().w_full().gap(12.0).items_start().child(fold);
    if !open {
        return all;
    }
    let field = |at: usize| {
        let (alias, name) = (ALIASES[at], capitalized(ALIASES[at]));
        let label = text(name.clone()).font(sizes::BODY).color(c.text_muted).a11y_hidden();
        let field = Field::new(format!("account-model-{alias}"), name, &adder.models[at]).placeholder(if free { words.model_local } else { words.model_default });
        let field = field.on_edit(move |app: &mut Snowkite| &mut app.claude.adder.models[at]).on_submit(submit).tall();
        col().flex_basis(0.0).grow(1.0).min_w(0.0).gap(4.0).child(label).child(field.build(theme))
    };
    let all = all.child(row().w_full().gap(8.0).children((0..ALIASES.len()).map(field))).child(note(words.models_hint, theme));
    if *provider != ApiProvider::Bedrock {
        return all;
    }
    let region = Field::new("account-region", words.region, &adder.region).on_edit(|app: &mut Snowkite| &mut app.claude.adder.region).on_submit(submit);
    all.child(labelled(words.region, region, theme))
}

/// Closed once the server was told; what is typed stays otherwise.
fn send(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) {
    if tell(app, message, tx) {
        close(app);
    }
}

fn subscribe(app: &mut Snowkite, tx: &mut Tx) {
    let name = js::trim(&app.claude.adder.name.text).to_owned();
    if app.claude.adder.step == Some(Step::Subscription) && !name.is_empty() {
        send(app, &ClientMessage::AddAccount { name }, tx);
    }
}

fn submit(app: &mut Snowkite, tx: &mut Tx) {
    let adder = &app.claude.adder;
    let Some(Step::Key { provider, account }) = &adder.step else { return };
    if !adder.ready(provider, account.as_ref()) {
        return;
    }
    let Ok(api) = api::parse(&adder.typed(provider)) else { return };
    let key = js::trim(&adder.key.text).to_owned();
    let message = match account {
        Some(id) => ClientMessage::UpdateApiAccount { id: id.clone(), api, key: (!key.is_empty()).then(|| key.into()) },
        None => {
            let name = match js::trim(&adder.name.text) {
                "" => t().common.accounts.providers.get(provider.as_str()).unwrap_or_default(),
                name => name,
            };
            ClientMessage::AddApiAccount { name: name.to_owned(), api, key: key.into() }
        }
    };
    send(app, &message, tx);
}
