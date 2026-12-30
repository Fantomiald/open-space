//! The model, the effort, the permissions, the account and the agent of a session, or of the one about to start: a
//! button that says them, and the panel it opens above it, with a list beside it for what has many choices.

use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{Align, Color, Cursor, Cx, El, Gradient, LoopSpec, ScrollSpec, Shadow, Side, TextEdit, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::capitalized;
use snowkite_core::protocol::{AccountColor, AccountInfo, ApiProvider, ClientMessage, Effort, PermissionMode, Session, WorkerOption};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::accounts::agents::{agent_name, worker_limit};
use snowkite_core::state::accounts::spend::{amount_text, uncounted_mark};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::mode_label;
use snowkite_core::words::t;

use super::Open;
use crate::icons::fibre::fibre;
use crate::icons::marks::{Badge, agent_badge};
use crate::kit::over::over;
use crate::kit::shown::meter;
use crate::kit::{Field, digits, ring, switch};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons};

mod read;
#[cfg(test)]
mod tests;

use read::{Read, read};

/// The account a session runs on, or the new one will. `started`: it has a conversation to take with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountChoice {
    pub id: String,
    pub started: bool,
}

/// What a session runs on, `claude` or an agent. `blocked`: why it cannot change here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderChoice {
    pub value: String,
    pub started: bool,
    pub blocked: Option<String>,
}

/// What the panel shows: the settings of a session, or those a new one will start with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tuning {
    pub model: String,
    pub effort: Option<Effort>,
    pub ultracode: bool,
    pub fast_mode: bool,
    pub fast_mode_blocked: Option<String>,
    pub permission_mode: PermissionMode,
    /// the agent's own options as the session has them now
    pub agent_options: Option<Vec<WorkerOption>>,
    /// what was chosen for those it has not said yet
    pub chosen: BTreeMap<String, String>,
    /// the model the session is really on, when it said so
    pub active_model: String,
    pub cwd: String,
    pub machine: Option<String>,
    /// a branch of its own, for a new session in a repository; none where it is not offered
    pub isolated: Option<bool>,
    pub account: Option<AccountChoice>,
    pub provider: Option<ProviderChoice>,
    /// its button is an icon
    pub compact: bool,
    /// the model and its effort alone, without the permissions nor the chevron
    pub short: bool,
    /// the key of what the panel stays inside: the session's own window when several are side by side
    pub within: Option<String>,
}

impl Tuning {
    fn who(&self) -> Option<&str> {
        self.provider.as_ref().map(|provider| provider.value.as_str()).filter(|value| !value.is_empty())
    }

    /// Those of a session of the list.
    pub fn of(session: &Session) -> Self {
        let on = session.provider.as_deref().filter(|on| !on.is_empty() && *on != "claude");
        let model = on.map_or_else(|| session.model.clone(), |on| session.provider_models.as_ref().and_then(|models| models.get(on)).cloned().unwrap_or_default());
        Self {
            model,
            effort: session.effort.clone(),
            ultracode: session.ultracode,
            fast_mode: session.fast_mode,
            fast_mode_blocked: session.fast_mode_blocked.clone(),
            permission_mode: session.permission_mode.clone(),
            agent_options: session.agent_options.clone(),
            chosen: on.and_then(|on| session.provider_options.as_ref().and_then(|options| options.get(on))).cloned().unwrap_or_default(),
            active_model: session.active_model.clone(),
            cwd: session.cwd.clone(),
            machine: session.machine.clone(),
            account: session.machine.is_none().then(|| AccountChoice { id: session.account.clone().unwrap_or_default(), started: session.resumable }),
            provider: Some(ProviderChoice {
                value: on.unwrap_or("claude").to_owned(),
                started: true,
                blocked: session.untrusted.then(|| t().composer.tune.provider_untrusted.to_owned()),
            }),
            ..Self::default()
        }
    }
}

/// What was changed, and only that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TuneChange {
    pub model: Option<String>,
    /// empty for the model's own
    pub effort: Option<Effort>,
    pub ultracode: Option<bool>,
    pub fast_mode: Option<bool>,
    pub permission_mode: Option<PermissionMode>,
    pub options: Option<BTreeMap<String, String>>,
}

/// One choice made in the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Tuned {
    Change(TuneChange),
    Account(String),
    Provider(String),
    Isolated(bool),
}

impl Tuned {
    /// What the server is asked for a session of the list; a branch of its own is only for a new one.
    pub fn message(self, session_id: &str) -> Option<ClientMessage> {
        let session_id = session_id.to_owned();
        Some(match self {
            Self::Change(TuneChange { model, effort, ultracode, fast_mode, permission_mode, options }) => {
                ClientMessage::Tune { session_id, model, effort, ultracode, fast_mode, permission_mode, options }
            }
            Self::Account(account) => ClientMessage::SessionAccount { session_id, account },
            Self::Provider(to) => ClientMessage::SwitchProvider { session_id, to },
            Self::Isolated(_) => return None,
        })
    }
}

type Tunings = Rc<dyn Fn(&Snowkite) -> Option<Tuning>>;
type Emit = Rc<dyn Fn(&mut Snowkite, Tuned, &mut Tx)>;

/// The list beside the panel.
#[derive(Clone, Debug, PartialEq)]
enum List {
    Account,
    Model,
    Option(String),
}

pub(super) struct OpenTune {
    key: String,
    window: Option<String>,
    tuning: Tunings,
    emit: Emit,
    list: Option<List>,
    /// the model last sent for an agent that does not name its own
    sent: String,
}

/// What is typed in the panel. Not in `OpenTune`: a field may still be drawn in the frame that closes it.
#[derive(Default)]
pub(super) struct Typed {
    pub(super) find: TextEdit,
    model: TextEdit,
}

/// The button of a session of the list. It sends what is chosen at once.
pub fn session_tune_menu(app: &Snowkite, key: &str, session_id: &str, compact: bool, within: Option<&str>) -> Option<El> {
    let (id, within) = (session_id.to_owned(), within.map(str::to_owned));
    let tuning = move |app: &Snowkite| {
        let session = app.state.sessions().iter().find(|session| session.id == id)?;
        Some(Tuning { compact, within: within.clone(), ..Tuning::of(session) })
    };
    let id = session_id.to_owned();
    tune_menu(app, key, tuning, move |app, tuned, tx| {
        if let Some(message) = tuned.message(&id) {
            app.act(tx, |desk| desk.send(&message));
        }
    })
}

/// The button that says what `tuning` holds, keyed `<key>-trigger`; `on_tune` is told each choice. Both are asked again for
/// each frame: the panel follows what changes while it is open, and closes once there is nothing left to tune.
pub fn tune_menu(app: &Snowkite, key: &str, tuning: impl Fn(&Snowkite) -> Option<Tuning> + 'static, on_tune: impl Fn(&mut Snowkite, Tuned, &mut Tx) + 'static) -> Option<El> {
    let shown = tuning(app)?;
    let (tuning, emit): (Tunings, Emit) = (Rc::new(tuning), Rc::new(on_tune));
    let read = read(app, &shown);
    let open = matches!(&app.menus.open, Some(Open::Tune(open)) if open.key == key);
    let opened = key.to_owned();
    let press = move |app: &mut Snowkite, tx: &mut Tx| toggle(app, tx, &opened, &tuning, &emit);
    let (summary, name) = (read.summary(&shown), t().composer.tune.title);
    let said = if shown.compact { format!("{name}: {summary}") } else { summary.clone() };
    let body = ring(chip(&shown, &read, open, &app.look.theme), &app.look.theme).key(format!("{key}-trigger")).help(summary);
    Some(headless::Button::new(body).label(said).on_press(press).build().expanded(open))
}

fn toggle(app: &mut Snowkite, tx: &mut Tx, key: &str, tuning: &Tunings, emit: &Emit) {
    if let Some(open) = opened(app)
        && open.key == key
        && open.window.as_deref() == tx.window_key()
    {
        app.menus.open = None;
        return;
    }
    let Some(shown) = tuning(app) else { return };
    let read = read(app, &shown);
    let first = if read.several && read.own_account.is_some() {
        "account"
    } else if read.agent.is_some() && !read.has_models {
        "model-input"
    } else {
        "model"
    };
    tx.focus_when_shown(format!("{key}-{first}"), false);
    let sent = read.agent_chosen.clone();
    app.menus.typed = Typed { model: TextEdit::new(&sent), ..Typed::default() };
    app.menus.open =
        Some(Open::Tune(Box::new(OpenTune { key: key.to_owned(), window: tx.window_key().map(str::to_owned), tuning: tuning.clone(), emit: emit.clone(), list: None, sent })));
}

fn opened(app: &mut Snowkite) -> Option<&mut OpenTune> {
    match &mut app.menus.open {
        Some(Open::Tune(open)) => Some(open),
        _ => None,
    }
}

/// Once a frame: closes with what it tunes, and follows a model changed elsewhere.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let Some(Open::Tune(open)) = &app.menus.open else { return false };
    if open.window.as_deref() != tx.window_key() {
        return false;
    }
    let Some(shown) = (open.tuning)(app) else {
        app.menus.open = None;
        return true;
    };
    let chosen = read(app, &shown).agent_chosen;
    let Some(open) = opened(app).filter(|open| open.sent != chosen) else { return false };
    open.sent.clone_from(&chosen);
    app.menus.typed.model.replace_text(&chosen);
    true
}

/// Closes the panel, what was typed in its field kept as leaving the field keeps it.
pub(super) fn leave(app: &mut Snowkite, tx: &mut Tx) {
    commit_model(app, tx);
    app.menus.open = None;
}

fn show_list(app: &mut Snowkite, list: Option<List>, tx: &mut Tx) {
    let Some(open) = opened(app) else { return };
    if open.list == list {
        return;
    }
    if list == Some(List::Account) {
        tx.focus_when_shown(format!("{}-find", open.key), false);
    }
    open.list = list;
    app.menus.typed.find.clear();
}

/// A choice of the list beside the panel, which it closes: the keyboard goes back to the row the list came from.
fn choose(app: &mut Snowkite, tx: &mut Tx, tuned: impl IntoIterator<Item = Tuned>) {
    let Some(open) = opened(app) else { return };
    let from = open.list.as_ref().map(|list| row_key(&open.key, list));
    show_list(app, None, tx);
    if let Some(from) = from {
        tx.focus(from, false);
    }
    for one in tuned {
        tell(app, tx, one);
    }
}

fn tell(app: &mut Snowkite, tx: &mut Tx, tuned: Tuned) {
    let Some(open) = opened(app) else { return };
    let emit = open.emit.clone();
    emit(app, tuned, tx);
}

fn commit_model(app: &mut Snowkite, tx: &mut Tx) {
    let typed = app.menus.typed.model.text.trim().to_owned();
    let Some(open) = opened(app) else { return };
    if typed == open.sent {
        return;
    }
    open.sent.clone_from(&typed);
    tell(app, tx, Tuned::Change(TuneChange { model: Some(typed), ..TuneChange::default() }));
}

fn row_key(key: &str, list: &List) -> String {
    match list {
        List::Account => format!("{key}-account"),
        List::Model => format!("{key}-model"),
        List::Option(id) => format!("{key}-option-{id}"),
    }
}

/// How hot an effort is: its colour, and how far it glows.
fn heat(effort: &str, c: &Colors) -> Option<(Color, f32)> {
    Some(match effort {
        "low" => (c.working, 3.0),
        "medium" => (c.reply, 5.0),
        "high" => (c.permission, 8.0),
        "xhigh" => (c.error, 11.0),
        "max" => (c.peer, 15.0),
        _ => return None,
    })
}

fn rainbow(c: &Colors) -> [(f32, Color); 7] {
    let stops = [c.working, c.reply, c.permission, c.error, c.peer, c.accent, c.working];
    std::array::from_fn(|at| (at as f32 / 6.0, stops[at]))
}

fn shimmering(words: El, c: &Colors) -> El {
    words.text_gradient(Gradient::linear(std::f32::consts::FRAC_PI_2, rainbow(c)))
}

fn turning(theme: &Theme, radius: f32) -> El {
    fibre(&rainbow(&theme.colors), 1.5, radius, 3.6)
}

/// The mark of an account: Claude's in the colour chosen for it, or that of the maker of its key.
fn account_badge(account: &AccountInfo, size: f32, c: &Colors) -> El {
    let Some(api) = &account.api else {
        let color = match account.color {
            Some(AccountColor::Green) => c.account_green,
            Some(AccountColor::Violet) => c.account_violet,
            Some(AccountColor::Pink) => c.account_pink,
            Some(AccountColor::Teal) => c.account_teal,
            Some(AccountColor::Sand) => c.account_sand,
            _ => c.account_orange,
        };
        return agent_badge("claude", size, Badge::Here(color));
    };
    let color = match api.provider {
        ApiProvider::Deepseek => c.working,
        ApiProvider::Bedrock => c.permission,
        ApiProvider::Openrouter => c.text,
        _ => c.text_secondary,
    };
    let mark = icons::sized(icons::provider_icon(api.provider.as_str()), (size * 0.62).round()).color(color);
    el().size(size, size).center().radius(size / 2.0).fill(c.tint_2).child(mark).a11y_hidden()
}

pub fn cli_badge(cli: &str, missing: bool, size: f32, c: &Colors) -> El {
    let look = match cli {
        _ if missing => Badge::Missing { edge: c.line, text: c.text_muted },
        "codex" => Badge::Here(c.codex),
        "gemini" => Badge::Here(c.gemini),
        "kimi" => Badge::Here(c.kimi),
        "opencode" => Badge::Here(c.opencode),
        _ => Badge::Here(c.custom_agent),
    };
    agent_badge(cli, size, look)
}

fn chip(tuning: &Tuning, read: &Read, open: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let badge = match (&read.agent, read.account_shown()) {
        (Some(cli), _) => Some(cli_badge(cli, false, 16.0, c)),
        (None, Some(account)) => Some(account_badge(account, 16.0, c)),
        _ => None,
    };
    let mut body = row().h(sizes::HEIGHT).items_center().justify_center().gap(6.0).radius(sizes::RADIUS_MD).hover_fill(c.field).cursor(Cursor::Pointer).hover_group();
    if open {
        body = body.fill(c.field);
    }
    let lit = |icon: El, color| icons::sized(icon, sizes::ICON_SM).color(color);
    body = if tuning.compact {
        body.w(sizes::HEIGHT).child(badge.unwrap_or_else(|| lit(icons::tune(), c.text_secondary)))
    } else {
        let part = |words: String, color| text(words).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(color).a11y_hidden();
        let who = tuning.who();
        let ultracode = tuning.ultracode && provider_can(who, Capability::Ultracode);
        let fast = tuning.fast_mode && provider_can(who, Capability::FastMode) || read.agent_fast(tuning);
        let level = if read.agent.is_some() { read.level(tuning) } else { read.effort.clone() };
        let shown = if read.agent.is_some() { level.clone() } else { read::effort_name(&level, false) };
        let mut said = row().shrink().min_w(0.0).items_center().child(part(read.model_label(), c.text_secondary).group_color(c.text).truncate().shrink());
        if !level.is_empty() && (read.agent.is_some() || read.efforts) {
            let shown = part(shown, heat(&level, c).map_or(c.text_muted, |(color, _)| color));
            said = said.child(part(" · ".into(), c.text_muted)).child(if level == "max" { shimmering(shown, c) } else { shown });
        }
        let short = tuning.short && read.agent.is_none();
        if !short {
            said = said.child(part(format!(" · {}", read::mode_name(tuning).to_lowercase()), c.text_muted));
        }
        body.px(8.0)
            .shrink()
            .min_w(0.0)
            .max_w_full()
            .children(badge)
            .children(ultracode.then(|| lit(icons::ultracode(), c.permission)))
            .children(fast.then(|| lit(icons::fast(), c.working)))
            .child(said)
            .children((!short).then(|| lit(icons::chevron_down(), c.text_muted)))
    };
    if tuning.ultracode { body.child(turning(theme, sizes::RADIUS_MD)) } else { body }
}

/// A title over a choice.
const MARK: TextStyle = TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM).lh(sizes::TEXT_2XS * sizes::LEADING);
const WIDTH: f32 = 336.0;
const LIST_WIDTH: f32 = 304.0;

/// Longer than this, what a choice is for goes under its name, in full.
const SHORT_HINT: usize = 24;
/// from a row to the edge of the panel
const INSET: f32 = 4.0;

pub(super) fn overlay(app: &Snowkite, open: &OpenTune, cx: &mut Cx<Snowkite>) -> Option<El> {
    if open.window.as_deref() != cx.window_key() {
        return None;
    }
    let tuning = (open.tuning)(app)?;
    let read = read(app, &tuning);
    let theme = &app.look.theme;
    let place = |surface: El, name: &str, title: &str| {
        let surface = surface.key(format!("{}-{name}", open.key)).role("group").label(title.to_owned()).focus_return(format!("{}-trigger", open.key));
        let close = |app: &mut Snowkite, tx: &mut Tx| {
            let Some(open) = opened(app) else { return };
            let back = format!("{}-trigger", open.key);
            app.menus.open = None;
            tx.return_focus(back, true);
        };
        surface.chain_on_escape(close).transition(Transition::opacity())
    };
    let words = &t().composer.tune;
    let mut panel = surface(theme).w(WIDTH).anchored_fit(format!("{}-trigger", open.key), Side::Top, Align::Start, 8.0).anchored_round();
    if let Some(within) = &tuning.within {
        panel = panel.anchored_in(within.clone());
    }
    if tuning.ultracode {
        panel = panel.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 28.0, spread: 0.0, color: theme.colors.peer.alpha(0.22), inset: false });
    }
    // what does not fit scrolls
    let main = col().w_full().min_h(0.0).shrink().padding(4.0).scroll(ScrollSpec::default()).children(settings(open, &tuning, &read, app));
    panel = panel.child(main).children(tuning.ultracode.then(|| turning(theme, sizes::RADIUS_LG))).child(outside(&open.key));
    let mut layer = vec![place(panel, "panel", words.title)];
    if let Some((title, rows)) = beside(open, &tuning, &read, app) {
        let from = row_key(&open.key, open.list.as_ref()?);
        let list = surface(theme).w(LIST_WIDTH).padding(8.0).gap(8.0).children(rows);
        layer.push(place(list.anchored_fit(from, Side::Right, Align::Start, 8.0 + INSET).anchored_round(), "list", &title));
    }
    Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
}

/// Closes the panel at a press anywhere else, which goes to what it was made on.
fn outside(key: &str) -> El {
    let inside = ["trigger", "panel", "list"].map(|name| format!("{key}-{name}"));
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().on_any_press(move |_: &mut Snowkite, _, point, tx: &mut Tx| {
        let inside = inside.clone();
        tx.elements_at(point.window_x, point.window_y, move |app: &mut Snowkite, stack, tx| {
            if !stack.iter().any(|one| one.key().is_some_and(|key| inside.iter().any(|inside| inside == key))) {
                leave(app, tx);
            }
        });
    })
}

fn surface(theme: &Theme) -> El {
    let c = &theme.colors;
    theme.menu.iter().fold(col().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line), |ground, shadow| ground.box_shadow(*shadow))
}

fn heading(words: &str, c: &Colors) -> El {
    text(words.to_owned()).font(MARK).color(c.text_muted).px(8.0).pt(8.0).pb(4.0)
}

fn note(words: &str, c: &Colors) -> El {
    text(words.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap().w_full().px(8.0).pb(4.0)
}

/// A row that opens a list, or one of a list: a button once [`pressed`].
fn line(key: String, on: bool, c: &Colors) -> El {
    let body = row().w_full().min_h(sizes::HEIGHT).px(8.0).py(4.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).focus_ring(2.0, -2.0, c.focus);
    let body = body.key(key).cursor(Cursor::Pointer).hover_fill(c.tint_2);
    if on { body.fill(c.tint_2) } else { body }
}

fn pressed(body: El, name: &str, disabled: bool, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    headless::Button::new(body).label(name).disabled(disabled).on_press(press).build()
}

fn name_of(words: &str, marks: &[&str], c: &Colors) -> El {
    let marks = marks.iter().map(|mark| text((*mark).to_owned()).font(sizes::SMALL).color(c.permission).wrap().a11y_hidden());
    col().grow(1.0).min_w(0.0).child(text(words.to_owned()).font(sizes::SMALL).color(c.text).truncate().a11y_hidden()).children(marks)
}

fn faint(words: String, c: &Colors) -> El {
    digits(text(words).font(sizes::SMALL)).color(c.text_muted).a11y_hidden()
}

/// The choices side by side, all as wide.
fn segments(key: &str, name: &str, choices: Vec<Segment>, chosen: Option<usize>, columns: Option<usize>, theme: &Theme) -> headless::Segmented {
    let c = &theme.colors;
    // four to a line, as wide as if there were four
    let quarter = (WIDTH - 2.0 * INSET - 2.0 * 8.0 - 2.0 * 2.0 - 3.0) / 4.0;
    let ground = row().key(key.to_owned()).padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2).w_full();
    let mut control = headless::Segmented::new(key).label(name).selected_opt(chosen).wrap(true).no_focus_follows();
    for (at, choice) in choices.into_iter().enumerate() {
        let on = chosen == Some(at);
        let ink = if on { c.text } else { c.text_muted };
        let hot = choice.heat.as_deref().and_then(|effort| heat(effort, c)).filter(|_| on);
        let words = text(choice.name.clone()).key("words").font(sizes::LABEL).color(hot.map_or(ink, |(color, _)| color)).truncate().shrink().a11y_hidden();
        let words = if on || choice.disabled { words } else { words.group_color(c.text) };
        let mut body = row().h(sizes::HEIGHT_SMALL).px(1.0).items_center().justify_center().radius(sizes::RADIUS_SM).hover_group();
        body = if columns.is_some() { body.w(quarter) } else { body.grow(1.0).flex_basis(0.0).min_w(0.0) };
        body = match hot {
            Some((color, glow)) => {
                let lit = [(0.0, c.accent.alpha(0.1)), (1.0, color.alpha(0.26))];
                let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: color.alpha(0.45), inset: true };
                let shine = |blur: f32, spread, alpha| Shadow { x: 0.0, y: 0.0, blur, spread, color: color.alpha(alpha), inset: false };
                let body = body.linear_gradient(std::f32::consts::FRAC_PI_2, lit).box_shadow(edge).box_shadow(shine(glow, glow / 4.0, 0.45));
                // the highest one breathes, under its words
                let breath = el().absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_SM).box_shadow(shine(18.0, 4.0, 0.3)).looping(LoopSpec::opacity(1.4, 0.0, 0.0, 1.0));
                body.children((choice.heat.as_deref() == Some("max")).then(|| breath.inert().a11y_hidden()))
            }
            None if on => body.fill(c.tint_2),
            None => body,
        };
        body = body.child(words);
        body = match choice.help {
            Some(help) => body.help(help),
            None => body.help_when_descendant_truncated("words", choice.name.clone(), None),
        };
        body = if choice.disabled { body.opacity(0.45) } else { body.cursor(Cursor::Pointer) };
        let body = body.key(format!("{key}-{}", choice.id)).focus_ring(2.0, -2.0, c.focus);
        control = control.item(headless::SegmentedItem::new(choice.id, choice.name).disabled(choice.disabled).visual(body));
    }
    control.container(if columns.is_some() { ground.wrap() } else { ground })
}

#[derive(Default)]
struct Segment {
    id: String,
    name: String,
    help: Option<String>,
    disabled: bool,
    /// an effort, lit by how high it is
    heat: Option<String>,
}

/// Of the settings, those of an option of the agent: its value, or none when it is the one it has.
fn option_change(option: &WorkerOption, current: &str, value: &str) -> Option<Tuned> {
    (value != current).then(|| Tuned::Change(TuneChange { options: Some(BTreeMap::from([(option.id.clone(), value.to_owned())])), ..TuneChange::default() }))
}

fn settings(open: &OpenTune, tuning: &Tuning, read: &Read, app: &Snowkite) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.tune;
    let key = &open.key;
    let framed = |control: El| el().w_full().px(8.0).pt(2.0).pb(6.0).child(control);
    let opens = |list: List, name: String, hovers: bool, children: Vec<El>| {
        let on = open.list.as_ref() == Some(&list);
        let body = line(row_key(key, &list), on, c).children(children).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted));
        let (shown, hovered) = (list.clone(), list);
        let body = pressed(body, &name, false, move |app, tx| show_list(app, (!on).then(|| shown.clone()), tx)).expanded(on);
        if !hovers {
            return body;
        }
        body.on_hover_change(move |app: &mut Snowkite, inside, tx| {
            if inside {
                show_list(app, Some(hovered.clone()), tx);
            }
        })
    };
    let mut sections: Vec<Vec<El>> = vec![];

    if let Some(own) = read.own_account.filter(|_| read.several) {
        let (badge, name, mark, usage) = match &read.agent {
            Some(cli) => {
                (cli_badge(cli, !read.status.contains_key(cli), 20.0, c), agent_name(cli, read.preferences), None, read::agent_main_usage(read.details.get(cli), read.now))
            }
            None => (account_badge(own, 20.0, c), read::account_name(own), uncounted_mark(own), read::short_usage(own, read.now)),
        };
        let marks: Vec<&str> = mark.into_iter().collect();
        let said = format!("{}: {name}", words.account);
        sections.push(vec![heading(words.account, c), opens(List::Account, said, true, vec![badge, name_of(&name, &marks, c), faint(usage, c)])]);
    }
    if let Some(provider) = tuning.provider.as_ref().filter(|_| tuning.machine.is_some() && !read.agents.is_empty()) {
        let ids: Vec<String> = std::iter::once("claude".to_owned()).chain(read.agents.iter().cloned()).collect();
        let choices = ids.iter().map(|cli| Segment {
            id: cli.clone(),
            name: agent_name(cli, read.preferences),
            disabled: cli != "claude" && (provider.blocked.is_some() || !read.ready(cli)),
            ..Segment::default()
        });
        let chosen = ids.iter().position(|cli| *cli == provider.value);
        let control = segments(&format!("{key}-runs-on"), words.runs_on, choices.collect(), chosen, Some(4), theme).on_select_tx(move |app: &mut Snowkite, at, _: &str, tx| {
            if chosen != Some(at) {
                tell(app, tx, Tuned::Provider(ids[at].clone()));
            }
        });
        let mut section = vec![heading(words.runs_on, c), framed(control.build())];
        section.extend(provider.blocked.as_ref().map(|why| note(why, c)));
        sections.push(section);
    }

    let mut section = vec![heading(words.model, c)];
    if read.agent.is_some() && !read.has_models {
        let field = Field::new(format!("{key}-model-input"), words.model, &app.menus.typed.model)
            .placeholder(words.agent_default)
            .tall()
            .on_edit(|app: &mut Snowkite| &mut app.menus.typed.model)
            .on_submit(commit_model)
            .on_blur(commit_model);
        section.push(framed(field.build(theme)));
    } else {
        let hint = if read.agent.is_some() { String::new() } else { read::model_hint(&read.model) };
        let name = read::short_model_name(&read.model);
        section.push(opens(List::Model, format!("{}: {name}", words.model), true, vec![name_of(&name, &[], c), faint(hint, c)]));
    }
    if read.agent.is_some() && tuning.provider.as_ref().is_some_and(|provider| provider.started) {
        section.push(note(words.agent_model_next, c));
    }
    sections.push(section);

    if read.efforts {
        let steps: Vec<String> = std::iter::once(String::new()).chain(read.model.efforts.iter().map(|effort| effort.as_str().to_owned())).collect();
        let id = |step: &str| if step.is_empty() { "auto".to_owned() } else { step.to_owned() };
        let choices = steps.iter().map(|step| Segment { id: id(step), name: read::effort_name(step, true), heat: Some(step.clone()), ..Segment::default() }).collect();
        let chosen = steps.iter().position(|step| *step == read.effort);
        let control = segments(&format!("{key}-effort"), words.effort, choices, chosen, None, theme).on_select_tx(move |app: &mut Snowkite, at, _: &str, tx| {
            tell(app, tx, Tuned::Change(TuneChange { effort: Some(Effort::from(steps[at].as_str())), ..TuneChange::default() }));
        });
        sections.push(vec![heading(words.effort, c), framed(control.build())]);
    }
    let picked = |option: &WorkerOption, name: &str, effort: bool| {
        let current = read.current(tuning, option);
        let choices = option.values.iter().map(|value| Segment {
            id: value.id.clone(),
            name: if effort { read::level_name(&value.id) } else { value.name.clone() },
            help: Some(value.description.clone().unwrap_or_else(|| value.name.clone())),
            heat: effort.then(|| value.id.clone()),
            ..Segment::default()
        });
        let chosen = option.values.iter().position(|value| value.id == current);
        let of = option.clone();
        let key = if effort { format!("{key}-effort") } else { row_key(key, &List::Option(option.id.clone())) };
        let control = segments(&key, name, choices.collect(), chosen, None, theme).on_select_tx(move |app: &mut Snowkite, at, _: &str, tx| {
            if let Some(change) = option_change(&of, &current, &of.values[at].id) {
                tell(app, tx, change);
            }
        });
        vec![heading(name, c), framed(control.build())]
    };
    if let Some(at) = read.agent_effort {
        sections.push(picked(&read.options[at], words.effort, true));
    }
    for (at, option) in read.options.iter().enumerate() {
        if Some(at) == read.agent_effort || read.toggles.iter().any(|toggle| toggle.at == at) {
            continue;
        }
        if read::inline_option(option) {
            sections.push(picked(option, &option.name, false));
        } else {
            let current = read.current(tuning, option);
            let name = option.values.iter().find(|value| value.id == current).map_or(current.as_str(), |value| value.name.as_str());
            sections.push(vec![heading(&option.name, c), opens(List::Option(option.id.clone()), format!("{}: {name}", option.name), false, vec![name_of(name, &[], c)])]);
        }
    }

    // skipping every question is never offered
    let modes = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
    let choices = modes.iter().map(|mode| Segment {
        id: mode.as_str().to_owned(),
        name: words.modes.get(mode.as_str()).unwrap_or(mode.as_str()).to_owned(),
        help: Some(mode_label(mode.clone(), false).to_owned()),
        ..Segment::default()
    });
    let chosen = modes.iter().position(|mode| *mode == tuning.permission_mode);
    let control = segments(&format!("{key}-permissions"), words.permissions, choices.collect(), chosen, None, theme).on_select_tx(move |app: &mut Snowkite, at, _: &str, tx| {
        tell(app, tx, Tuned::Change(TuneChange { permission_mode: Some(modes[at].clone()), ..TuneChange::default() }));
    });
    sections.push(vec![heading(words.permissions, c), framed(control.build())]);

    let switches = switches(key, tuning, read, theme);
    if !switches.is_empty() {
        sections.push(vec![col().w_full().pt(4.0).children(switches)]);
    }
    let mut shown = vec![];
    for (at, section) in sections.into_iter().enumerate() {
        if at > 0 {
            // from one edge of the panel to the other
            shown.push(el().key(format!("line{at}")).h(1.0).mx(-4.0).fill(c.tint_2));
        }
        shown.push(col().key(format!("section{at}")).w_full().gap(2.0).pb(4.0).children(section));
    }
    shown
}

/// One that is on or off, its whole row the control.
fn switch_row(key: String, name: &str, icon: Option<(El, Color)>, on: bool, theme: &Theme, change: impl Fn(&mut Snowkite, bool, &mut Tx) + 'static) -> El {
    let c = &theme.colors;
    let icon = icon.map(|(icon, lit)| icons::sized(icon, sizes::ICON_SM).color(if on { lit } else { c.text_muted }));
    let words = text(name.to_owned()).font(sizes::LABEL).color(c.text).truncate().a11y_hidden();
    let words = if on && name == t().composer.tune.ultracode { shimmering(words, c) } else { words };
    let track = switch(format!("{key}-track"), name, on).build(theme).inert().a11y_hidden();
    let body = row().w_full().h(sizes::HEIGHT).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_1).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let body = body.children(icon).child(row().grow(1.0).min_w(0.0).child(words)).child(track).key(key);
    headless::Switch::new(on, body).label(name).on_toggle_tx(move |app: &mut Snowkite, tx: &mut Tx| change(app, !on, tx)).build()
}

fn switches(key: &str, tuning: &Tuning, read: &Read, theme: &Theme) -> Vec<El> {
    let c = &theme.colors;
    let words = &t().composer.tune;
    let mut rows = vec![];
    if let Some(isolated) = tuning.isolated {
        let icon = Some((icons::branch(), c.accent));
        rows.push(switch_row(format!("{key}-isolate"), t().branches.launcher.title, icon, isolated, theme, |app, on, tx| tell(app, tx, Tuned::Isolated(on))));
    }
    for toggle in &read.toggles {
        let option = read.options[toggle.at].clone();
        let current = read.current(tuning, &option);
        let speed = read::is_speed_option(&option);
        let name = if speed { capitalized(words.fast) } else { option.name.clone() };
        let (on, off) = (toggle.on.clone(), toggle.off.clone());
        let shown = current == on;
        rows.push(switch_row(format!("{key}-switch-{}", option.id), &name, speed.then(|| (icons::fast(), c.working)), shown, theme, move |app, to, tx| {
            if let Some(change) = option_change(&option, &current, if to { &on } else { &off }) {
                tell(app, tx, change);
            }
        }));
    }
    if read.fast {
        let change = |app: &mut Snowkite, on, tx: &mut Tx| tell(app, tx, Tuned::Change(TuneChange { fast_mode: Some(on), ..TuneChange::default() }));
        let mut fast = switch_row(format!("{key}-fast"), &capitalized(words.fast), Some((icons::fast(), c.working)), tuning.fast_mode, theme, change);
        let why = tuning.fast_mode_blocked.as_deref().filter(|_| tuning.fast_mode).map(read::fast_note);
        if let Some(why) = &why {
            fast = fast.description(why.clone());
        }
        rows.push(fast);
        rows.extend(why.map(|why| note(&why, c)));
    }
    if read.ultracode {
        let change = |app: &mut Snowkite, on, tx: &mut Tx| tell(app, tx, Tuned::Change(TuneChange { ultracode: Some(on), ..TuneChange::default() }));
        rows.push(switch_row(format!("{key}-ultracode"), words.ultracode, Some((icons::ultracode(), c.permission)), tuning.ultracode, theme, change));
    }
    rows
}

/// The list beside the panel and its title, when the row it comes from is there.
fn beside(open: &OpenTune, tuning: &Tuning, read: &Read, app: &Snowkite) -> Option<(String, Vec<El>)> {
    let c = &app.look.theme.colors;
    let scrolled = |rows: Vec<El>| col().w_full().min_h(0.0).shrink().gap(2.0).scroll(ScrollSpec::default()).children(rows);
    let pick = |id: String, name: &str, hint: &str, on: bool, tuned: Option<Tuned>| {
        let mark = on.then(|| icons::sized(icons::check(), sizes::ICON_SM).color(c.accent));
        let said = text(hint.to_owned()).font(sizes::SMALL).color(c.text_muted).a11y_hidden();
        let called = text(name.to_owned()).font(sizes::SMALL).color(c.text).truncate().shrink().a11y_hidden();
        let body = if hint.chars().count() > SHORT_HINT {
            line(id, on, c).child(col().grow(1.0).shrink().min_w(0.0).child(called).child(said.wrap().w_full())).children(mark)
        } else {
            line(id, on, c).child(called).child(el().grow(1.0)).child(said.nowrap()).children(mark)
        };
        pressed(body, name, false, move |app, tx| choose(app, tx, tuned.clone())).role("radio").checked(on)
    };
    match open.list.as_ref()? {
        List::Account => {
            let account = tuning.account.as_ref().filter(|_| read.several && read.own_account.is_some())?;
            Some((t().common.accounts.session.to_owned(), accounts(open, tuning, account, read, app, scrolled)))
        }
        List::Model if read.agent.is_some() && !read.has_models => None,
        List::Model => {
            let rows = read.models.iter().map(|choice| {
                let model = if choice.value == "default" { String::new() } else { choice.value.clone() };
                let change = Tuned::Change(TuneChange { model: Some(model), ..TuneChange::default() });
                let hint = read::model_hint(choice);
                pick(format!("{}-model-{}", open.key, choice.value), &read::short_model_name(choice), &hint, choice.value == read.model.value, Some(change))
            });
            Some((t().composer.tune.model.to_owned(), vec![scrolled(rows.collect())]))
        }
        List::Option(id) => {
            let option = read.options.iter().find(|option| option.id == *id && !read::inline_option(option))?;
            let current = read.current(tuning, option);
            let rows = option.values.iter().map(|value| {
                let hint = value.description.as_deref().unwrap_or_default();
                pick(format!("{}-option-{id}-{}", open.key, value.id), &value.name, hint, value.id == current, option_change(option, &current, &value.id))
            });
            Some((option.name.clone(), vec![scrolled(rows.collect())]))
        }
    }
}

fn accounts(open: &OpenTune, tuning: &Tuning, own: &AccountChoice, read: &Read, app: &Snowkite, scrolled: impl Fn(Vec<El>) -> El) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.tune;
    let key = &open.key;
    let wanted = app.menus.typed.find.text.trim().to_lowercase();
    let used = |id: &str, name: &str, percent: f64| el().w(72.0).child(meter(&format!("{key}-meter-{id}"), name, (percent / 100.0) as f32, theme));
    let usage = |words: String| row().min_w(42.0).justify_end().child(faint(words, c));
    let body = |id: String, on: bool, disabled: bool| {
        let body = line(id, on, c);
        if disabled { body.hover_fill(Color::TRANSPARENT).cursor(Cursor::Default).opacity(0.45) } else { body }
    };
    let mut rows = vec![];
    for account in read::ordered_accounts(read.accounts, &read.default_account).into_iter().filter(|account| read::account_matches(account, &wanted)) {
        let name = read::account_name(account);
        let on = read.agent.is_none() && account.id == own.id;
        let disabled = account.needs_sign_in() || !read::account_allowed(account, read.own_account, own.started, &own.id);
        let marks: Vec<&str> = read::account_moved(account).then_some(t().common.accounts.moved_short).into_iter().chain(uncounted_mark(account)).collect();
        let level = read::usage_of(account, read.now).and_then(|(five, week)| five.or(week));
        let (gauge, said) = if account.api.is_some() {
            (None, amount_text(account))
        } else if account.needs_sign_in() {
            let words = &t().common.accounts;
            (None, if account.expired { words.expired } else { words.signed_out }.to_owned())
        } else {
            (level.map(|level| used(&account.id, &name, level)), level.map_or_else(|| "-".to_owned(), t().common.percent))
        };
        let full = format!("{name}, {said}");
        let mut row = body(format!("{key}-account-{}", account.id), on, disabled).child(account_badge(account, 20.0, c)).child(name_of(&name, &marks, c));
        row = row.children(gauge).child(usage(said));
        if let Some(email) = &account.claude.email {
            row = row.help(email.clone());
        }
        // from an agent, back to Claude first
        let back = read.agent.is_some().then(|| Tuned::Provider("claude".to_owned()));
        let tuned: Vec<Tuned> = back.into_iter().chain((account.id != own.id).then(|| Tuned::Account(account.id.clone()))).collect();
        rows.push(pressed(row, &full, disabled, move |app, tx| choose(app, tx, tuned.clone())).role("radio").checked(on));
    }
    let provider = tuning.provider.as_ref();
    let blocked = provider.and_then(|provider| provider.blocked.clone());
    let agents: Vec<&String> = read.agents.iter().filter(|cli| agent_name(cli, read.preferences).to_lowercase().contains(&wanted)).collect();
    for cli in &agents {
        let name = agent_name(cli, read.preferences);
        let (on, ready) = (read.agent.as_ref() == Some(cli), read.ready(cli));
        let limit = worker_limit(read.details.get(*cli), read.now).filter(|_| ready).map(|limit| limit.percent.round());
        let said = if ready { limit.map(t().common.percent).unwrap_or_default() } else { t().common.accounts.signed_out.to_owned() };
        let disabled = !ready || blocked.is_some();
        let mut row = body(format!("{key}-agent-{cli}"), on, disabled);
        let full = format!("{name}, {said}");
        row = row.child(cli_badge(cli, !read.status.contains_key(*cli), 20.0, c)).child(name_of(&name, &[], c));
        row = row.children(limit.map(|limit| used(cli, &name, limit))).child(usage(said));
        let help = if blocked.is_some() {
            blocked.clone()
        } else if !ready {
            Some((words.provider_signed_out)(&name))
        } else {
            (!on && provider.is_some_and(|provider| provider.started)).then(|| words.provider_switch.to_owned())
        };
        if let Some(help) = help {
            row = row.help(help);
        }
        let tuned = (!on).then(|| Tuned::Provider((*cli).clone()));
        rows.push(pressed(row, &full, disabled, move |app, tx| choose(app, tx, tuned.clone())).role("radio").checked(on));
    }
    let find = Field::new(format!("{key}-find"), words.find_account, &app.menus.typed.find)
        .placeholder(words.find_account)
        .icon(icons::search())
        .tall()
        .on_edit(|app: &mut Snowkite| &mut app.menus.typed.find);
    let nobody = rows.is_empty();
    let mut all = vec![find.build(theme)];
    all.push(if nobody { text(words.no_account.to_owned()).font(sizes::BODY).color(c.text_muted).padding(8.0) } else { scrolled(rows) });
    all.extend(blocked.filter(|_| !agents.is_empty()).map(|why| note(&why, c)));
    let add = line(format!("{key}-add-account"), false, c)
        .child(icons::sized(icons::plus(), sizes::ICON_SM).color(c.text_secondary))
        .child(text(t().common.accounts.add.to_owned()).font(sizes::SMALL).color(c.text_secondary).a11y_hidden());
    let add = pressed(add, t().common.accounts.add, false, |app, tx| {
        app.menus.open = None;
        app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None));
    });
    all.push(col().w_full().gap(8.0).child(el().w_full().h(1.0).fill(c.border)).child(add));
    all
}
