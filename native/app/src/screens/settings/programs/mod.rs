//! Settings > About and its programs (`src/command/Checkup.tsx`): the version, what is new, each agent's program and its
//! update, git and gh. [`agents`] and [`tools`] draw the title of their group too.

#[cfg(test)]
pub(super) mod tests;

use std::sync::LazyLock;
use std::time::SystemTime;

use rune::{Color, Cx, El, LiveRegion, Shadow, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::ago;
use snowkite_core::protocol::{self, AppUpdate, ClaudeUpdate, ClientMessage, Forge, Message, Preferences};
use snowkite_core::rules::providers::CLAUDE_INSTALL;
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::setup::{SetupState, setup_agents};
use snowkite_core::state::accounts::star::{ended, parse_prompt};
use snowkite_core::state::desk::{self, SettingsSection};
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::store::scope::{can, is_limited};
use snowkite_core::state::{Change, store};
use snowkite_core::words::t;

use crate::desktop::{files::open_link, update as updater};
use crate::icons::marks::{agent_logo, snowkite};
use crate::kit::shown::{Copied, copy_button, copyable_line};
use crate::kit::{Button, Tone};
use crate::screens::accounts::agents::node_text;
use crate::screens::settings::main::{
    self as settings,
    look::{HINT, PHONE, PHONE_SIDE, heavier},
};
use crate::screens::{notices, onboarding};
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

const REPOSITORY: &str = "https://github.com/Fantomiald/snowkite";
const BESIDE: f32 = 544.0;
const LOGO: f32 = 36.0;
const HERO: f32 = 600.0;

const INSTALL_GIT: &str = if cfg!(windows) { "winget install Git.Git" } else { "xcode-select --install" };
const INSTALL_GH: &str = if cfg!(windows) { "winget install GitHub.cli" } else { "brew install gh" };

#[derive(Default)]
pub struct Programs {
    /// About is open, and the computer was asked
    open: bool,
    /// the answer is not there yet
    asking: bool,
    /// the command copied last, by the key of its button
    copied: Option<(String, Copied)>,
}

/// Asks the computer when About opens, and each server that comes back meanwhile.
fn turned(app: &mut Snowkite) {
    let ui = app.state.desk.ui();
    let open = app.connected && ui.settings_open && ui.settings_section == SettingsSection::About && !is_limited(app.state.store.scope());
    if open == app.programs.open {
        return;
    }
    app.programs.open = open;
    app.programs.asking = open && serde_json::to_value(ClientMessage::CheckSetup).is_ok_and(|message| app.outbox.send(&message));
}

impl Place for Programs {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        if matches!(change, Change::Desk(desk::Change::Dialogs) | Change::Store(store::Change::Server | store::Change::Device)) {
            turned(app);
        }
    }

    fn heard(app: &mut Snowkite, text: &str, _: &mut Tx) {
        // the state says only what is new: the same answer is one too
        if app.programs.asking && text.contains(r#""t":"setup""#) && matches!(protocol::parse(text), Some(Message::Setup { .. })) {
            app.programs.asking = false;
        }
    }

    fn poll(app: &mut Snowkite, now: f64, _: &mut Tx) -> bool {
        app.programs.copied.as_mut().is_some_and(|(_, copied)| copied.poll(now))
    }
}

fn clock() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

/// How a program is.
#[derive(Clone, Copy, PartialEq)]
enum Health {
    Ready,
    SignedOut,
    Missing,
    Off,
    Checking,
}

impl Health {
    fn words(self) -> &'static str {
        let words = &t().settings.prefs.rows.checkup;
        match self {
            Self::Ready => words.ready,
            Self::SignedOut => words.signed_out,
            Self::Missing => words.missing,
            Self::Off => words.off,
            Self::Checking => words.checking,
        }
    }
}

/// An agent's program.
struct Program {
    cli: String,
    health: Health,
    /// installed, without the Node it runs on: said as missing, with why
    needs_node: bool,
    name: String,
    version: Option<String>,
    update: Option<ClaudeUpdate>,
    /// what updates it, none when Snowkite cannot
    run: Option<ClientMessage>,
}

/// The settings as they are here, being changed or not.
fn preferences(app: &Snowkite) -> Option<&Preferences> {
    settings::draft(app).or_else(|| app.state.store.preferences())
}

/// The agents there are, the ready ones first; Claude Code even when it is missing.
fn programs(app: &Snowkite) -> Vec<Program> {
    let (store, accounts) = (&app.state.store, &app.state.accounts);
    let (scope, home) = (store.scope(), store.home(None));
    let Some(preferences) = store.preferences() else { return vec![] };
    let found = home.claude.as_ref().filter(|claude| claude.found);
    let all = setup_agents(home.claude.as_ref(), accounts.claude(), &home.worker_status, preferences).into_iter().filter_map(|agent| {
        let claude = agent.cli == "claude";
        let needs_node = !claude && home.lacks_node(&agent.cli);
        let health = match agent.state {
            SetupState::SignedOut if claude && accounts.accounts().iter().any(|account| account.claude.logged_in) => Health::Ready,
            SetupState::Ready => Health::Ready,
            SetupState::SignedOut => Health::SignedOut,
            SetupState::Missing if claude || needs_node => Health::Missing,
            SetupState::Missing => return None,
        };
        if claude {
            let run = (can(scope, "updateClaude", None) && found.is_some()).then_some(ClientMessage::UpdateClaude);
            let version = home.claude.as_ref().and_then(|claude| claude.version.clone());
            return Some(Program { cli: agent.cli, health, needs_node, name: "Claude Code".to_owned(), version, update: accounts.claude_update().cloned(), run });
        }
        let program = accounts.setup().and_then(|setup| setup.agents.get(&agent.cli));
        let run = (!needs_node && can(scope, "updateAgent", None) && program.is_some_and(|program| program.updates)).then(|| ClientMessage::UpdateAgent { cli: agent.cli.clone() });
        let (name, version) = (agent_name(&agent.cli, preferences), program.and_then(|program| program.version.clone()));
        Some(Program { health, needs_node, name, version, update: accounts.agent_update(&agent.cli).cloned(), run, cli: agent.cli })
    });
    let mut all: Vec<Program> = all.collect();
    all.sort_by_key(|program| [Health::Ready, Health::SignedOut, Health::Missing].iter().position(|health| *health == program.health));
    all
}

fn send(message: ClientMessage) -> impl Fn(&mut Snowkite, &mut Tx) {
    move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&message));
    }
}

fn side(cx: &Cx<Snowkite>) -> f32 {
    if cx.window_width() <= PHONE { PHONE_SIDE } else { 0.0 }
}

fn beside(id: &str, cx: &Cx<Snowkite>) -> bool {
    cx.layout_size(&format!("programs-{id}")).map_or(cx.window_width() > PHONE, |[width, _]| width > BESIDE)
}

/// A list of programs under its title, `action` at the end of it. Keyed as the groups of the settings are.
fn group(id: &str, action: Option<El>, lines: Vec<El>, cx: &Cx<Snowkite>, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = t().settings.prefs.groups.get(id).unwrap_or_default();
    let font = TextStyle::new(sizes::TEXT_LG, sizes::SEMIBOLD).lh(24.0);
    let title = text(name).font(font).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
    let phone = cx.window_width() <= PHONE;
    let above = if phone { 24.0 } else { 40.0 };
    let title = row().key(format!("group-{id}")).w_full().pt(above).gap(8.0).items_center().child(title.min_h(sizes::HEIGHT)).children(action);
    let mut list = col().key(format!("programs-{id}")).w_full().role("list").label(name);
    for (at, line) in lines.into_iter().enumerate() {
        let over = if at > 0 { Some(c.tint_1) } else { (!phone).then_some(c.tint_4) };
        list = list.children(over.map(|color| el().w_full().h(1.0).fill(color))).child(line);
    }
    col().key(format!("groups-{id}")).w_full().px(side(cx)).gap(8.0).role("group").label(name).child(title).child(list)
}

/// A program: its logo, its name, how it is, and what can be done or sets it right, at its end or under it without the room.
struct Line<'a> {
    id: &'a str,
    logo: El,
    name: &'a str,
    version: Option<&'a str>,
    health: Health,
    /// after its version, once it is ready
    note: Option<&'a str>,
    action: Option<El>,
    /// the command to copy
    fix: Option<&'a str>,
    /// said instead of how it is, with why under it
    lacks: Option<(&'static str, El)>,
    beside: bool,
}

impl Line<'_> {
    fn build(self, app: &Snowkite) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let ready = self.health == Health::Ready;
        let dot = match self.health {
            Health::Ready => c.reply,
            Health::Missing | Health::SignedOut => c.permission,
            Health::Off | Health::Checking => c.idle,
        };
        let (lacking, why) = self.lacks.unzip();
        let said = match self.version.filter(|_| ready) {
            Some(version) => text(version.to_owned()).font(TextStyle { size: 11.5, ..HINT.mono() }),
            None => text(lacking.unwrap_or_else(|| self.health.words())).font(HINT),
        };
        let note = self.note.filter(|_| ready).map(|note| text(format!("· {note}")).font(HINT).color(c.text_muted).truncate().shrink().min_w(0.0));
        let meta = row().gap(6.0).items_center().child(el().size(6.0, 6.0).radius(3.0).fill(dot)).child(said.color(c.text_muted)).children(note);
        let name = text(self.name.to_owned()).font(heavier(sizes::BODY, sizes::MEDIUM)).color(c.text).truncate();
        let fix = self.fix.map(|command| {
            let key = format!("program-{}-copy", self.id);
            let other = Copied::default();
            let copied = app.programs.copied.as_ref().filter(|(ours, _)| *ours == key).map_or(&other, |(_, copied)| copied);
            let button = copy_button(&key, command, copied, returns(copied_of(&key)));
            copyable_line(command, self.beside, button, theme)
        });
        let (at_end, under) = if self.beside { (fix, None) } else { (None, fix) };
        let said = col().grow(1.0).flex_basis(0.0).min_w(if self.beside { 160.0 } else { 0.0 }).gap(2.0).child(name).child(meta);
        let line = row().w_full().gap(12.0).items_center().child(self.logo).child(said).children(self.action).children(at_end);
        let under = why.into_iter().chain(under).map(|under| col().w_full().pl(LOGO + 12.0).child(under));
        let body = col().key(format!("program-{}", self.id)).role("listitem").w_full().min_h(60.0).py(8.0).gap(10.0).justify_center();
        body.child(line).children(under)
    }
}

/// Lets a closure be known to give back what it is given.
fn returns<F: for<'a> Fn(&'a mut Snowkite) -> &'a mut Copied + Clone>(kept: F) -> F {
    kept
}

/// The mark of a button that copies: one at a time says that it did.
fn copied_of(key: &str) -> impl for<'a> Fn(&'a mut Snowkite) -> &'a mut Copied + Clone + 'static {
    let key = key.to_owned();
    move |app: &mut Snowkite| {
        let kept = &mut app.programs.copied;
        if kept.as_ref().is_some_and(|(ours, _)| *ours != key) {
            *kept = None;
        }
        &mut kept.get_or_insert_with(|| (key.clone(), Copied::default())).1
    }
}

/// The square a logo is in, in the agent's colour when its program is there.
fn logo(mark: El, color: Option<Color>, theme: &Theme) -> El {
    let c = &theme.colors;
    let (ground, edge) = color.map_or((c.tint_1, c.tint_2), |color| (color.alpha(0.14), color.alpha(0.24)));
    el().size(LOGO, LOGO).center().radius(sizes::RADIUS_MD).fill(ground).border(1.0, edge).child(mark.color(color.unwrap_or(c.text))).a11y_hidden()
}

fn agent_line(app: &Snowkite, program: &Program, beside: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let color = match snowkite_core::rules::providers::base_of(&program.cli).as_str() {
        _ if program.health == Health::Missing => None,
        "claude" => Some(c.account_orange),
        "codex" => Some(c.codex),
        "gemini" => Some(c.gemini),
        "kimi" => Some(c.kimi),
        "opencode" => Some(c.opencode),
        _ => Some(c.custom_agent),
    };
    let action = match program.health {
        Health::Missing => None,
        Health::SignedOut => {
            let login = Button::new(format!("program-{}-login", program.cli), t().common.accounts.login).small();
            let login = login.on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None)));
            Some(login.build(theme))
        }
        _ => program.run.as_ref().map(|run| update(program, run, theme)),
    };
    Line {
        id: &program.cli,
        logo: logo(agent_logo(&program.cli, 18.0), color, theme),
        name: &program.name,
        version: program.version.as_deref(),
        health: program.health,
        note: None,
        action,
        fix: (program.health == Health::Missing && !program.needs_node).then_some(CLAUDE_INSTALL),
        lacks: program.needs_node.then(|| {
            let why = (t().common.accounts.agents.needs_node)(&program.name);
            (t().onboarding.check.needs_node, node_text(&why, HINT, theme))
        }),
        beside,
    }
    .build(app)
}

/// The button that updates a program, or where its update is.
fn update(program: &Program, run: &ClientMessage, theme: &Theme) -> El {
    let c = &theme.colors;
    let (words, said) = (&t().settings.prefs.rows.checkup, &t().settings.prefs.update);
    let state = |icon: El, words: &'static str, ink: Color| {
        let body = row().key(format!("program-{}-state", program.cli)).gap(6.0).items_center().role("status").live_region(LiveRegion::Polite);
        body.child(icons::sized(icon, sizes::ICON_SM).color(ink)).child(text(words).font(HINT).color(ink))
    };
    let (name, why) = match &program.update {
        Some(ClaudeUpdate::Checking) => return state(icons::starting(), words.updating, c.text_muted),
        Some(ClaudeUpdate::UpToDate { .. }) => return state(icons::check(), said.up_to_date, c.reply),
        Some(ClaudeUpdate::Updated { .. }) => return state(icons::check(), said.updated, c.reply),
        Some(ClaudeUpdate::Failed { text }) => (said.retry, Some((said.failed)(text))),
        _ => (words.update, None),
    };
    let button = Button::new(format!("program-{}-update", program.cli), name).small().tone(Tone::Quiet).on_press(send(run.clone()));
    let button = if let Some(why) = why { button.help(why) } else { button };
    // its words are the same on every line: what is read out says which program
    button.build(theme).mr(-8.0).label(format!("{}: {}", words.update, program.name))
}

/// The version of Snowkite: the one of the project it was built from.
pub fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let package: serde_json::Value = serde_json::from_str(include_str!("../../../../../../package.json")).unwrap_or_default();
        package["version"].as_str().unwrap_or_default().to_owned()
    });
    &VERSION
}

fn open_news(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_settings(false, None, None));
    app.act(tx, |desk| desk.open_whats_new(true));
}

fn open_repository(app: &mut Snowkite, tx: &mut Tx) {
    // a star is asked for no more
    let over = ended(parse_prompt(app.state.desk.kept("star-prompt").unwrap_or(&serde_json::Value::Null)));
    app.act(tx, |desk| desk.keep("star-prompt", serde_json::to_value(over).unwrap_or_default()));
    open_link(REPOSITORY, tx);
}

/// Where Snowkite is with its updates, in words after a dot of its tone; what it is, before anything is known.
fn update_line(app: &Snowkite, theme: &Theme) -> El {
    let c = &theme.colors;
    let (words, rows) = (&t().settings.prefs.update, &t().settings.prefs.rows);
    let checked = || updater::looked(app).map(|at| (words.checked)(&ago(&Words, (clock() - at) as i64)));
    let (tone, said, why) = match notices::told_update(app).filter(|_| !is_limited(app.state.store.scope())) {
        Some(AppUpdate::Checking) => (Some(c.working), words.looking.to_owned(), None),
        Some(AppUpdate::Downloading { version, .. }) => (Some(c.working), (words.app_downloading)(&version), None),
        Some(AppUpdate::Ready { version }) => (Some(c.permission), (words.ready_line)(&version), None),
        Some(AppUpdate::Failed { text }) => (Some(c.error), words.unchecked.to_owned(), Some((words.failed)(&text))),
        Some(AppUpdate::UpToDate) => (Some(c.reply), checked().unwrap_or_else(|| words.up_to_date.to_owned()), None),
        None | Some(AppUpdate::Other) => match checked().filter(|_| !is_limited(app.state.store.scope())) {
            Some(said) => (Some(c.reply), said, None),
            None => (None, rows.version.tagline.to_owned(), None),
        },
    };
    let dot = tone.map(|tone| row().h(18.0).items_center().child(el().size(6.0, 6.0).radius(3.0).fill(tone)));
    let line = row().key("about-update").gap(8.0).items_start().role("status").live_region(LiveRegion::Polite);
    let line = line.children(dot).child(text(said).font(HINT).color(c.text_muted).wrap().shrink().min_w(0.0));
    if let Some(why) = why { line.help(why) } else { line }
}

/// The top of About: the version, where its update is, and the button that looks for one (`AboutHero`).
pub fn hero(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let phone = cx.window_width() <= PHONE;
    let stacked = phone || cx.layout_size("about").is_some_and(|[width, _]| width < HERO);
    let ring = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_4, inset: true };
    let mark = el().size(64.0, 64.0).center().radius(16.0).fill(c.floor).box_shadow(ring);
    let mark = mark.box_shadow(Shadow { y: 10.0, blur: 24.0, spread: 0.0, color: c.shade_2, inset: false, ..ring }).child(snowkite(32.0).color(c.text)).a11y_hidden();
    let name = text(t().settings.prefs.rows.version.title).font(sizes::TITLE.tracking(-0.4)).color(c.text);
    let number = text(version()).key("about-version").font(HINT.mono()).color(c.text_muted);
    let said = col().grow(1.0).min_w(0.0).gap(4.0).child(row().gap(10.0).items_baseline().child(name).child(number)).child(update_line(app, theme));

    // a package that does not update itself has the page of the releases under it
    let update = (!is_limited(app.state.store.scope()) && !updater::by_hand(app)).then(|| notices::update_action(app, cx).shrink_by(0.0));
    let body = col().key("about").w_full().padding(20.0).gap(16.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.node).border(1.0, c.tint_3);
    let body = body.radial_gradient([0.08, 0.5], [288.0, 144.0], [(0.0, c.tint_3), (1.0, c.tint_3.alpha(0.0))]);
    let line = row().w_full().gap(20.0).items_center().child(mark).child(said);
    let body = if stacked { body.child(line).children(update.map(|update| row().child(update))) } else { body.child(line.children(update)) };
    col().w_full().px(side(cx)).pt(if phone { 16.0 } else { 24.0 }).child(body)
}

/// What is new, the introduction and GitHub, at the end of About.
pub fn more(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let rows = &t().settings.prefs.rows;
    let news = Button::new("about-news", rows.links.title).on_press(open_news).build(theme);
    let intro = Button::new("about-intro", rows.links.intro).on_press(|app: &mut Snowkite, tx: &mut Tx| onboarding::replay(app, tx)).build(theme);
    let source = Button::new("about-github", "GitHub").icon(icons::star()).help(rows.star.hint).on_press(open_repository).build(theme).role("link");
    let links = row().py(12.0).gap(8.0).flex_wrap().child(news).child(intro).child(source);
    group("more", None, vec![links], cx, theme)
}

/// Each agent's program: its version and state, its update alone or all of them, a failure with its reason.
pub fn agents(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let programs = programs(app);
    let free = |program: &&Program| matches!(program.update, None | Some(ClaudeUpdate::Failed { .. }));
    let waiting: Vec<ClientMessage> = programs.iter().filter(free).filter_map(|program| program.run.clone()).collect();
    let all = (waiting.len() > 1).then(|| {
        let all = Button::new("programs-update-all", t().settings.prefs.rows.checkup.update_all).small().icon(icons::download());
        let all = all.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            // the first that cannot leave says why, for all
            app.act(tx, |desk| waiting.iter().all(|message| desk.send(message)));
        });
        all.build(theme)
    });
    let beside = beside("agents", cx);
    group("agents", all, programs.iter().map(|program| agent_line(app, program, beside)).collect(), cx, theme)
}

/// git and gh, with the command to copy when one is missing.
pub fn tools(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.prefs.rows.checkup;
    let setup = app.state.accounts.setup();
    let git = setup.and_then(|setup| setup.git.as_deref());
    let git_health = match setup {
        None => Health::Checking,
        Some(_) if git.is_some() => Health::Ready,
        Some(_) => Health::Missing,
    };
    let github = app.state.tools.forges().and_then(|all| all.iter().find(|status| status.forge == Forge::Github));
    let on = preferences(app).and_then(|now| now.forges.as_ref()).and_then(|forges| forges.get("github")) == Some(&true);
    let version = github.and_then(|github| github.version.as_deref()).filter(|version| !version.is_empty());
    let user = github.and_then(|github| github.accounts.first()).map(|account| account.user.as_str());
    let gh_health = match (github, version) {
        (None, _) => Health::Checking,
        (_, None) => Health::Missing,
        _ if !on => Health::Off,
        _ if user.is_some() => Health::Ready,
        _ => Health::SignedOut,
    };
    let turn_on = (gh_health == Health::Off).then(|| {
        let press = |app: &mut Snowkite, tx: &mut Tx| {
            settings::change(app, tx, |now| {
                now.forges.get_or_insert_default().insert("github".into(), true);
            });
        };
        Button::new("program-gh-on", words.turn_on).small().on_press(press).build(theme)
    });
    let icon = |icon: El| logo(icons::sized(icon, 18.0), None, theme);
    let beside = beside("checkup", cx);
    let lines = [
        Line {
            id: "git",
            logo: icon(icons::branch()),
            name: words.git,
            version: git,
            health: git_health,
            note: None,
            action: None,
            fix: (git_health == Health::Missing).then_some(INSTALL_GIT),
            lacks: None,
            beside,
        },
        Line {
            id: "gh",
            logo: icon(icons::pull_request()),
            name: words.gh,
            version: version.and_then(|version| version.split(' ').next()),
            health: gh_health,
            note: user,
            action: turn_on,
            fix: match gh_health {
                Health::SignedOut => Some("gh auth login"),
                Health::Missing => Some(INSTALL_GH),
                _ => None,
            },
            lacks: None,
            beside,
        },
    ];
    if is_limited(app.state.store.scope()) {
        return el();
    }
    group("checkup", Some(check_again(app)), lines.map(|line| line.build(app)).into(), cx, theme)
}

/// Asks the computer again.
fn check_again(app: &Snowkite) -> El {
    let words = &t().settings.prefs.rows.checkup;
    let button = Button::new("programs-check", if app.programs.asking { words.checking } else { words.again }).small().icon(icons::refresh()).busy(app.programs.asking);
    let ask = |app: &mut Snowkite, tx: &mut Tx| app.programs.asking = app.act(tx, |desk| desk.send(&ClientMessage::CheckSetup));
    button.on_press(ask).build(&app.look.theme)
}
