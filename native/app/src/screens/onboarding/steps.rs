//! The five steps of the first start, as the page draws them.

use rune::{Align, Color, Cursor, Cx, El, IntoPressHandler, Key, LiveRegion, ScrollSpec, Shadow, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::{capitalized, home_relative};
use snowkite_core::protocol::{ClientMessage, Isolate, Language, RootSuggestion};
use snowkite_core::rules::providers::{AskMode, is_built_in};
use snowkite_core::state::accounts::setup::{SetupAgent, SetupState, install_command, sign_in_line};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::words::t;

use super::setup::{self, Draft, Facts, List, STAGE, STEPS};
use super::{cover, look};
use crate::desktop::background;
use crate::icons::{self, fibre::fibre, marks};
use crate::kit::{Opt, over, select, switch};
use crate::screens::accounts::agents;
use crate::screens::accounts::agents::node_text;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, kit};

/// The rem of the page.
const REM: f32 = 16.0;
const TOP: f32 = 56.0;
const FOOT: f32 = 84.0;
const MARGIN: f32 = 10.0;
const CARD: f32 = 31.0 * REM;
const WIDE: f32 = 39.0 * REM + 24.0;
/// A window under these is narrow, or short.
const NARROW: f32 = 52.0 * REM;
const SHORT: f32 = 46.0 * REM;
const SMALL: f32 = 40.0 * REM;
/// The system's buttons are over the top of the window.
const TITLE_BAR: f32 = 20.0;
/// An agent's tile.
const TILE: f32 = 9.0 * REM;
const HINT: f32 = 12.5;

/// How large the window is, and what that changes.
#[derive(Clone, Copy)]
struct Room {
    /// of the card the steps are on
    width: f32,
    height: f32,
    narrow: bool,
    short: bool,
    small: bool,
}

struct Draw<'a> {
    app: &'a Snowkite,
    theme: &'a Theme,
    draft: &'a Draft,
    facts: Facts,
    room: Room,
}

fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * sizes::LEADING)
}

fn said(words: impl Into<String>, size: f32, color: Color) -> El {
    text(words.into()).font(font(size, sizes::REGULAR)).color(color)
}

/// What is pressed: its own ring, and its name.
fn press<M>(key: impl Into<String>, name: &str, body: El, press: impl IntoPressHandler<M>) -> El {
    headless::Button::new(body.key(key.into()).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, look::RING.color())).label(name).on_press(press).build()
}

/// A choice among some.
fn radio<M>(key: impl Into<String>, name: &str, on: bool, body: El, chosen: impl IntoPressHandler<M>) -> El {
    press(key, name, body, chosen).role("radio").checked(on)
}

fn inset(width: f32, color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: width, color, inset: true }
}

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let setup = &app.onboarding.setup;
    let draft = setup.draft.as_ref()?;
    let theme = look::classic();
    let c = &theme.colors;
    let (width, height) = cx.window_size();
    let whole = cover("setup", t().onboarding.label).fill(c.floor).on_key_preview(setup::key).key_layer(setup::key);
    if let Some(opening) = setup::opening(app) {
        return Some(whole.child(opening.draw(setup::skip, theme, (width, height))));
    }
    if !setup::on_steps(app) {
        return Some(whole);
    }
    let bar = if !background::headless() && cx.titlebar_inset() > 0.0 { TITLE_BAR } else { 0.0 };
    let room =
        Room { width: width - 64.0 - 2.0 * MARGIN, height: height - bar - 2.0 * MARGIN - TOP - FOOT, narrow: width <= NARROW, short: height <= SHORT, small: width <= SMALL };
    let draw = Draw { app, theme, draft, facts: setup::facts(app, draft), room };
    let mut layer = vec![];
    let stage = draw.stage(cx, &mut layer);
    let mut body = row().key("setup-app").w_full().h_full().pt(bar).transition(Transition::opacity()).transition_motion(sizes::ease(0.9), sizes::ease(setup::LEAVE));
    if !room.narrow {
        body = body.child(draw.rail());
    }
    let body = body.child(stage);
    let left = setup.leaving.is_some();
    let body = if left { body.opacity(0.0).blur(6.0).scale(0.985).inert().a11y_hidden() } else { body };
    let body = body.opacity_motion(sizes::ease(setup::LEAVE)).blur_motion(sizes::ease(setup::LEAVE)).scale_motion(sizes::ease(setup::LEAVE));
    if setup.catalog {
        let title = t().common.accounts.agents.others;
        let close = |app: &mut Snowkite, tx: &mut Tx| {
            app.onboarding.setup.catalog = false;
            tx.focus(STAGE, false);
        };
        layer.push(kit::Dialog::new("setup-catalog", title).child(agents::catalog(app, cx)).on_close(close).build(&app.look.theme, (width, height)));
    }
    let mut whole = whole.child(over(body, layer));
    if bar > 0.0 {
        whole = whole.child(el().key("setup-title-bar").absolute(0.0, 0.0).w_full().h(bar).window_drag().a11y_hidden());
    }
    Some(whole.children(notices(app, width)))
}

/// What the window says at its top: this screen covers the messages there.
fn notices(app: &Snowkite, width: f32) -> Option<El> {
    let c = &app.look.theme.colors;
    let toasts = &app.state.desk.ui().toasts;
    let gone = app.state.store.gone().then_some(t().common.notices.stopped);
    let line = |words: &str, dot: Color| {
        let shadow = Shadow { x: 0.0, y: 16.0, blur: 40.0, spread: 0.0, color: c.shade_3, inset: false };
        let line = row().max_w(28.0 * REM).min_h(40.0).px(14.0).gap(8.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line).box_shadow(shadow);
        let words = text(words.to_owned()).font(sizes::SMALL).color(c.text).wrap_anywhere().min_w(0.0).shrink().a11y_hidden();
        line.child(el().size(6.0, 6.0).radius(3.0).fill(dot).shrink_by(0.0)).child(words)
    };
    let standing = gone.filter(|gone| !toasts.iter().any(|toast| toast.text == *gone));
    let standing = standing.map(|gone| line(gone, c.error).key("setup-gone").role("status").label(gone).live_region(LiveRegion::Polite));
    let said: Vec<El> = toasts
        .iter()
        .map(|toast| {
            let id = toast.id;
            let dot = match toast.kind {
                ToastKind::Error => c.error,
                ToastKind::Success => c.reply,
                ToastKind::Info => c.text_muted,
            };
            let dismiss = move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.dismiss_toast(id));
            press(format!("setup-toast-{id}"), &toast.text, line(&toast.text, dot), dismiss).live_region(LiveRegion::Polite)
        })
        .collect();
    if standing.is_none() && said.is_empty() {
        return None;
    }
    let stack = col().key("setup-toast").w((width - 2.0 * sizes::GUTTER).min(28.0 * REM)).gap(8.0).items_center().children(standing).children(said);
    Some(row().absolute(0.0, 8.0).w_full().justify_center().child(stack))
}

impl Draw<'_> {
    /// The rail of the window to come, for the eye only.
    fn rail(&self) -> El {
        let c = &self.theme.colors;
        let card = || col().padding(4.0).gap(4.0).items_center().radius(14.0).fill(c.nav).border(1.0, c.tint_2);
        let tile = |icon: El, here: bool| {
            let tile = el().size(36.0, 36.0).center().radius(9.0).child(icons::sized(icon, sizes::ICON_MD).color(if here { c.text_muted } else { c.text_faint }));
            if here { tile.fill(c.tint_1) } else { tile }
        };
        let places = card()
            .child(col().pt(10.0).pb(4.0).child(marks::snowkite(22.0).color(c.text)))
            .child(col().py(4.0).child(el().w(24.0).h(1.0).fill(c.tint_2)))
            .child(tile(icons::sessions(), true))
            .child(tile(icons::pipeline(), false))
            .child(tile(icons::automaton(), false))
            .child(tile(icons::mcp(), false))
            .child(tile(icons::mods(), false));
        let tools = card().child(tile(icons::search(), false)).child(tile(icons::settings(), false));
        let come = Transition::offset(-24.0, 0.0).combined(Transition::opacity());
        let rail = col().w(48.0).h_full().justify_between().child(places).child(tools).transition(come).transition_motion(sizes::ease(0.9), sizes::ease(0.14)).enter_delay(0.2);
        col().key("setup-rail").w(64.0).h_full().py(MARGIN).pl(MARGIN).child(rail).inert().a11y_hidden()
    }

    /// The card the steps are on. It has the keyboard while no control has.
    fn stage(&self, cx: &mut Cx<Snowkite>, layer: &mut Vec<El>) -> El {
        let c = &self.theme.colors;
        let step = self.draft.step;
        let way = if self.app.onboarding.setup.forward { 18.0 } else { -18.0 };
        let moves = |x: f32| Transition::offset(x, 0.0).combined(Transition::opacity()).combined(Transition::blur(6.0));
        let body = match step {
            0 => self.check(),
            1 => self.folders(),
            2 => self.work(layer),
            3 => self.notify(),
            _ => self.launch(),
        };
        let (px, py) = if self.room.small { (16.0, 16.0) } else { (40.0, 24.0) };
        // in the middle while it fits, from its top otherwise
        let body = body.w_full().min_h(self.room.height).px(px).py(py).items_center();
        let body = if self.room.narrow { body } else { body.justify_center() };
        let page = col()
            .key(format!("setup-step-{step}"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .scroll(ScrollSpec::default())
            .transition(Transition::asymmetric(moves(way), moves(-way)))
            .transition_motion(sizes::ease(0.52), sizes::ease(0.42))
            .child(body);
        let dawn = [(0.0, look::DAWN.color()), (0.7, look::DAWN.color().alpha(0.0))];
        let ground = el()
            .linear_gradient(std::f32::consts::PI, [(0.0, look::STAGE[0].color()), (1.0, look::STAGE[1].color())])
            .child(el().absolute(0.0, 0.0).w_full().h_full().radial_gradient([0.5, 0.0], [cx.window_width() * 0.6, self.room.height * 0.6], dawn).inert());
        let stage = col()
            .key(STAGE)
            .role("main")
            .label(self.title())
            .focusable(true)
            .tab_index(-1)
            .autofocus()
            .no_focus_ring()
            .w_full()
            .h_full()
            .radius(sizes::RADIUS_XL)
            .clip_rounded(sizes::RADIUS_XL)
            .child(ground.absolute(0.0, 0.0).w_full().h_full())
            .child(self.top(layer))
            .child(el().w_full().grow(1.0).min_h(0.0).clip_x().child(page))
            .child(self.foot())
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_XL).border(1.0, c.tint_2).inert());
        col().grow(1.0).min_w(0.0).h_full().padding(if self.room.small { 8.0 } else { MARGIN }).child(stage)
    }

    fn title(&self) -> String {
        let words = &t().onboarding;
        match self.draft.step {
            0 => self.check_words().0,
            1 => words.folders.title.to_owned(),
            2 => words.work.title.to_owned(),
            3 => words.notify.title.to_owned(),
            _ => words.launch.title.to_owned(),
        }
    }

    fn top(&self, layer: &mut Vec<El>) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding;
        let place = text(words.label).font(font(HINT, sizes::MEDIUM)).color(c.text_muted);
        let crumb = row().gap(8.0).child(place).child(said((words.count)((self.draft.step + 1) as f64, STEPS as f64), HINT, c.text_faint));
        let languages = vec![Opt::new("fr", "Français"), Opt::new("en", "English")];
        let now = self.app.state.store.preferences().and_then(|now| now.language.as_ref()).map_or("en", Language::as_str);
        let open = self.app.onboarding.setup.list == Some(List::Language);
        let chosen = select("setup-language", t().settings.language, languages, Some(now), open)
            .list_width(160.0)
            .on_open(|app: &mut Snowkite, open, _: &mut Tx| app.onboarding.setup.list = open.then_some(List::Language))
            .on_choose(|app: &mut Snowkite, id, tx: &mut Tx| setup::speak(app, Language::from(id), tx));
        let side = if self.room.small { 16.0 } else { 22.0 };
        row().w_full().h(TOP).px(side).items_center().justify_between().child(crumb).child(row().w(104.0).child(chosen.build(self.theme, layer)))
    }

    fn foot(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding;
        let step = self.draft.step;
        let blocked = step == 0 && self.facts.blocked();
        let quiet = |key: &str, name: &'static str, pressed: fn(&mut Snowkite, &mut Tx)| {
            let words = text(name).font(font(13.5, sizes::MEDIUM)).color(c.text_muted).group_color(c.text).a11y_hidden();
            press(key, name, row().h(38.0).px(16.0).items_center().radius(10.0).hover_group().hover_fill(c.tint_1).child(words), pressed)
        };
        let left = if blocked {
            quiet("setup-without", words.check.without, |app, tx| setup::go(app, 1, tx))
        } else if step > 0 {
            quiet("setup-back", words.back, setup::back)
        } else {
            el()
        };
        let main = |name: &'static str, enter: bool, on: bool| {
            let key = text("⏎").font(TextStyle::new(11.0, sizes::REGULAR).mono()).color(c.accent_text.alpha(0.5));
            let key = enter.then(|| row().px(6.0).py(1.0).radius(5.0).fill(c.accent_text.alpha(0.07)).child(key).a11y_hidden());
            let words = text(name).font(font(13.5, sizes::MEDIUM)).color(c.accent_text).a11y_hidden();
            let body = row().h(38.0).px(16.0).gap(10.0).items_center().radius(10.0).fill(c.accent).child(words).children(key);
            let body = if on { body.hover_fill(c.accent.mix(Color::WHITE, 0.6)).press_scale(0.98).cursor(Cursor::Pointer) } else { body.opacity(0.35) };
            headless::Button::new(body.key("setup-next").focus_ring(2.0, 2.0, look::RING.color())).label(name).disabled(!on).on_press(setup::next).build()
        };
        let right = if blocked {
            main(words.check.again, false, true)
        } else if step < STEPS - 1 {
            main(words.next, true, self.facts.goes_on(step))
        } else {
            main(words.launch.open, true, true)
        };
        let dots = (0..STEPS).map(|at| {
            let (width, color) = if at == step { (20.0, c.text) } else { (6.0, if at < step { c.text.alpha(0.32) } else { c.tint_3 }) };
            el().key(format!("dot-{at}")).w(width).h(6.0).radius(3.0).fill(color)
        });
        let dots = row().absolute(0.0, 0.0).w_full().h_full().items_center().justify_center().gap(6.0).children(dots).inert().a11y_hidden();
        row().w_full().h(FOOT).px(if self.room.small { 16.0 } else { 28.0 }).items_center().justify_between().child(dots).child(left).child(right)
    }

    fn head(&self, above: Option<El>, gap: f32, title: String, lead: String) -> El {
        let c = &self.theme.colors;
        let above = above.filter(|_| !self.room.short);
        let size = if self.room.small { 24.0 } else { 30.0 };
        let over = if above.is_some() { gap } else { 0.0 };
        let title = text(title.clone())
            .font(TextStyle::new(size, sizes::SEMIBOLD).lh(size * 1.5).tracking(size * -0.03))
            .color(c.text)
            .align(Align::Center)
            .wrap()
            .role("heading")
            .label(title);
        let lead = said(lead, 14.5, c.text_muted).wrap().align(Align::Center).font(TextStyle::new(14.5, sizes::REGULAR).lh(14.5 * 1.55));
        col().w_full().items_center().children(above).child(title.pt(over)).child(col().max_w(30.0 * REM).pt(8.0).pb(if self.room.small { 20.0 } else { 30.0 }).child(lead))
    }

    /// The tile over the title, with the light that runs round it while something is looked for.
    fn orb(&self, icon: El, lit: bool) -> El {
        let c = &self.theme.colors;
        let size = if self.room.small { 72.0 } else { 104.0 };
        let radius = if self.room.small { 20.0 } else { 30.0 };
        let halo = look::halo(size + 80.0, [look::ORB_LIGHT, look::ORB_LIGHT], 0.65).absolute(-40.0, -40.0);
        let ground = el().absolute(0.0, 0.0).w_full().h_full().radius(radius);
        let ground = ground.linear_gradient(std::f32::consts::PI, [(0.0, look::ORB[0].color()), (1.0, look::ORB[1].color())]);
        let ground = ground.box_shadow(Shadow { x: 0.0, y: 20.0, blur: 60.0, spread: -20.0, color: look::ORB_SHADOW.color(), inset: false }).box_shadow(inset(1.0, c.tint_3));
        let light = lit.then(|| fibre(&light(), 1.0, radius, 2.2));
        el().size(size, size).center().child(halo).child(ground).child(icon.color(c.accent)).children(light).a11y_hidden()
    }

    fn icon_orb(&self, icon: El) -> El {
        self.orb(icons::sized(icon, 38.0), false)
    }

    /// The card of a step's rows.
    fn card(&self, width: f32) -> El {
        let c = &self.theme.colors;
        col().w_full().max_w(width).radius(14.0).fill(c.nav).border(1.0, c.tint_2)
    }

    // The computer and its agents

    fn check_words(&self) -> (String, String) {
        let words = &t().onboarding.check;
        let facts = &self.facts;
        if !facts.checked {
            (words.title.to_owned(), words.lead.to_owned())
        } else if facts.ready.len() > 1 {
            (words.which.to_owned(), words.which_lead.to_owned())
        } else if let Some(chosen) = &facts.chosen {
            (words.ready.to_owned(), (words.ready_lead)(&setup::name_of(self.app, chosen)))
        } else if let Some(out) = facts.signed_out() {
            ((words.connect)(&setup::name_of(self.app, &out.cli)), words.connect_lead.to_owned())
        } else {
            (words.install.to_owned(), words.install_lead.to_owned())
        }
    }

    /// The agent whose help is shown: the one asked for, else the first that only lacks an account.
    fn helped(&self) -> Option<&SetupAgent> {
        let facts = &self.facts;
        let first = || facts.blocked().then(|| facts.signed_out()).flatten().map(|agent| agent.cli.as_str());
        let cli = self.app.onboarding.setup.opened.as_deref().or_else(first)?;
        facts.agents.iter().find(|agent| agent.cli == cli && agent.state != SetupState::Ready)
    }

    fn check(&self) -> El {
        let words = &t().onboarding.check;
        let (title, lead) = self.check_words();
        let checked = self.facts.checked;
        let helped = self.helped().filter(|_| checked);
        let head = self.head(Some(self.orb(marks::snowkite(42.0), !checked)), 24.0, title, lead);
        let tiles = self.facts.agents.iter().enumerate().map(|(at, agent)| self.tile(at, agent, helped));
        // side by side as long as the card has room for them, a little over its margins if need be
        let line = self.facts.agents.len() as f32 * (TILE + 12.0) - 12.0;
        let fits = !self.room.narrow && line <= self.room.width - 16.0;
        let around = if fits { row().w(line).shrink_by(0.0) } else { row().w_full().flex_wrap().justify_center() };
        let tiles = around.gap(12.0).role("radiogroup").label(words.which).children(tiles);
        let step = col().child(head).child(tiles);
        let step = if checked { step.child(self.more()) } else { step };
        step.child(col().w_full().max_w(48.0 * REM).min_h(6.75 * REM).pt(18.0).items_center().live_region(LiveRegion::Polite).children(if checked {
            self.detail(helped)
        } else {
            None
        }))
    }

    /// An agent that is installed and cannot run for want of Node.
    fn lacks_node(&self, cli: &str) -> bool {
        cli != "claude" && self.app.state.store.home(None).lacks_node(cli)
    }

    fn state_words(&self, agent: &SetupAgent) -> String {
        let words = &t().onboarding.check;
        if self.lacks_node(&agent.cli) {
            return words.needs_node.to_owned();
        }
        match agent.state {
            SetupState::SignedOut => return words.signed_out.to_owned(),
            SetupState::Missing => return words.missing.to_owned(),
            SetupState::Ready => {}
        }
        let plan = |plan: Option<&String>| plan.filter(|plan| !plan.is_empty()).map(|plan| capitalized(plan));
        let state = &self.app.state;
        let said = match agent.cli.as_str() {
            "claude" => plan(state.accounts.claude().and_then(|account| account.plan.as_ref())).map(|plan| (words.plan)(&plan)),
            "codex" => plan(state.store.home(None).worker_details.get("codex").and_then(|details| details.plan.as_ref())).map(|plan| format!("ChatGPT {plan}")),
            _ => None,
        };
        said.unwrap_or_else(|| words.connected.to_owned())
    }

    fn tile(&self, at: usize, agent: &SetupAgent, helped: Option<&SetupAgent>) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.check;
        let setup = &self.app.onboarding.setup;
        let (hidden, busy) = (at >= setup.revealed, at >= setup.settled);
        let ready = !busy && agent.state == SetupState::Ready;
        let chosen = self.facts.checked && self.facts.chosen.as_deref() == Some(agent.cli.as_str());
        let open = helped.is_some_and(|helped| helped.cli == agent.cli);
        let nothing = self.facts.blocked() && self.facts.signed_out().is_none();
        let faint = (hidden || !busy && agent.state == SetupState::Missing) && !open && !nothing;
        let name = setup::name_of(self.app, &agent.cli);
        let state = if hidden {
            String::new()
        } else if busy {
            words.checking.to_owned()
        } else {
            self.state_words(agent)
        };
        let ink = match snowkite_core::rules::providers::base_of(&agent.cli).as_str() {
            _ if !ready => c.text_muted,
            "claude" => c.account_orange,
            "codex" => c.codex,
            "gemini" => c.gemini,
            "kimi" => c.kimi,
            "opencode" => c.opencode,
            _ => c.custom_agent,
        };
        let warns = self.facts.blocked() && agent.state == SetupState::SignedOut;
        let content = col()
            .w_full()
            .items_center()
            .child(marks::agent_logo(&agent.cli, 30.0).color(ink).opacity(if faint { 0.45 } else { 1.0 }))
            .child(text(name.clone()).font(font(14.0, sizes::SEMIBOLD)).color(if faint { c.text_muted } else { c.text }).truncate().max_w_full().pt(16.0))
            .child(said(state.clone(), HINT, if warns { c.permission } else { c.text_muted }).min_h(HINT * 1.5).pt(2.0));
        let width = if self.room.narrow { 12.0 * REM } else { TILE };
        let edge = if chosen { inset(1.5, c.accent) } else { inset(1.0, if open { c.tint_4 } else { c.tint_2 }) };
        let mut body = col().w(width).pt(22.0).px(8.0).pb(16.0).radius(14.0).fill(if chosen || open { c.canvas } else { c.nav }).hover_fill(c.canvas).box_shadow(edge);
        if chosen {
            body = body.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 4.0, color: c.accent.alpha(0.14), inset: false });
        }
        body = body.child(content.a11y_hidden());
        if chosen {
            let check = icons::sized(icons::check(), 11.0).color(c.accent_text);
            body = body.child(el().pin(None, Some(9.0), Some(9.0), None).size(18.0, 18.0).radius(9.0).fill(c.accent).center().child(check).a11y_hidden());
        }
        if busy && !hidden {
            body = body.child(fibre(&light(), 1.0, 14.0, 0.9));
        }
        let cli = agent.cli.clone();
        let label = if state.is_empty() { name } else { format!("{name}, {state}") };
        let tile = press(format!("setup-agent-{cli}"), &label, body, move |app: &mut Snowkite, tx: &mut Tx| setup::press_agent(app, &cli, tx));
        if ready { tile.role("radio").checked(chosen) } else { tile.expanded(open) }
    }

    /// What else is installed here, and all there is.
    fn more(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.check;
        let here = setup::also_here(self.app);
        let title = (!here.is_empty()).then(|| said(words.also_here, HINT, c.text_muted));
        let offers = here.into_iter().map(|offer| {
            let name = (words.add_agent)(&offer.name);
            let body = row().h(30.0).px(10.0).gap(6.0).items_center().radius(8.0).fill(c.nav).hover_fill(c.canvas).border(1.0, c.tint_2).help(name.clone());
            let body = body.child(marks::agent_logo(&offer.cli, 14.0).color(c.text)).child(said(offer.name, HINT, c.text).a11y_hidden());
            let body = body.child(icons::sized(icons::plus(), 14.0).color(c.text));
            let cli = offer.cli;
            press(format!("setup-add-{cli}"), &name, body, move |app: &mut Snowkite, tx: &mut Tx| setup::add_agent(app, &cli, tx))
        });
        let all = text(words.others).font(font(HINT, sizes::REGULAR)).color(c.text_muted).group_color(c.text).a11y_hidden();
        let all = row().h(30.0).px(10.0).items_center().radius(8.0).hover_group().child(all);
        let all = press("setup-all-agents", words.others, all, |app: &mut Snowkite, _: &mut Tx| app.onboarding.setup.catalog = true);
        row().w_full().flex_wrap().items_center().justify_center().gap(8.0).pt(18.0).children(title).children(offers).child(all)
    }

    fn detail(&self, helped: Option<&SetupAgent>) -> Option<El> {
        let words = &t().onboarding.check;
        if let Some(agent) = helped {
            return Some(self.agent_help(agent).key(format!("help-{}", agent.cli)));
        }
        if self.app.onboarding.setup.git == Some(None) {
            let command = if cfg!(windows) { "winget install Git.Git" } else { "xcode-select --install" };
            return Some(self.help(words.git_missing, words.git_why, Some(self.command(command))).key("help-git"));
        }
        let agent = self.facts.chosen.as_deref().filter(|agent| *agent != "claude")?;
        let only = said((words.claude_only)(&setup::name_of(self.app, agent)), HINT, self.theme.colors.text_muted).wrap().align(Align::Center);
        Some(only.key(format!("only-{agent}")))
    }

    fn agent_help(&self, agent: &SetupAgent) -> El {
        let words = &t().onboarding.check;
        let cli = agent.cli.as_str();
        let name = setup::name_of(self.app, cli);
        if self.lacks_node(cli) {
            let why = (t().common.accounts.agents.needs_node)(&name);
            // while nothing else is ready, the foot of the page checks again
            let again = (!self.facts.blocked()).then(|| self.allow("setup-node-again", words.again, false, false, setup::look_again));
            return self.help_with(words.needs_node, Some(node_text(&why, TextStyle::new(HINT, sizes::REGULAR).lh(HINT * 1.5), self.theme)), again);
        }
        if agent.state == SetupState::Missing {
            let (needs, after) = match cli {
                "claude" => (words.needs.claude, words.after.claude),
                "codex" => (words.needs.codex, words.after.codex),
                "gemini" => (words.needs.gemini, words.after.gemini),
                "kimi" => (words.needs.kimi, words.after.kimi),
                "opencode" => (words.needs.opencode, words.after.opencode),
                _ => (name.as_str(), ""),
            };
            return self.help(needs, after, Some(self.command(&install_command(cli, cfg!(windows)))));
        }
        let title = (words.connect)(&name);
        if cli == "claude" {
            let busy = self.app.state.accounts.claude().is_some_and(|account| account.busy.is_some());
            let sign_in = |app: &mut Snowkite, tx: &mut Tx| {
                setup::send(app, &ClientMessage::ClaudeLogin, tx);
            };
            return self.help(&title, words.browser, Some(self.allow("setup-sign-in", words.sign_in, false, busy, sign_in)));
        }
        if !is_built_in(cli) {
            return self.help(&title, words.custom_sign_in, None);
        }
        self.help(&title, if cli == "kimi" { words.after.kimi } else { words.terminal }, Some(self.command(&sign_in_line(cli))))
    }

    fn row(&self, title: &str, hint: &str, control: Option<El>) -> El {
        let hint = (!hint.is_empty()).then(|| said(hint, HINT, self.theme.colors.text_muted).wrap());
        self.row_with(title, hint, control)
    }

    fn row_with(&self, title: &str, hint: Option<El>, control: Option<El>) -> El {
        let c = &self.theme.colors;
        let mut words = col().min_w(0.0).shrink().child(text(title.to_owned()).font(font(13.5, sizes::MEDIUM)).color(c.text).wrap());
        words = words.children(hint.map(|hint| hint.pt(2.0)));
        row().w_full().items_center().justify_between().gap(20.0).child(words).children(control)
    }

    fn help(&self, title: &str, hint: &str, control: Option<El>) -> El {
        let hint = (!hint.is_empty()).then(|| said(hint, HINT, self.theme.colors.text_muted).wrap());
        self.help_with(title, hint, control)
    }

    fn help_with(&self, title: &str, hint: Option<El>, control: Option<El>) -> El {
        let c = &self.theme.colors;
        let card = |body: El| body.w_full().min_h(70.0).px(16.0).py(12.0).radius(14.0).fill(c.nav).border(1.0, c.tint_2);
        if self.room.narrow {
            return card(col().gap(10.0).child(self.row_with(title, hint, None)).children(control));
        }
        card(self.row_with(title, hint, control))
    }

    fn command(&self, command: &str) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.check;
        let name = if self.app.onboarding.setup.copied { words.copied } else { words.copy };
        let copy = row().h(22.0).px(8.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_2).hover_group();
        let copy = copy.child(said(name, 11.5, c.text_muted).group_color(c.text).a11y_hidden());
        let copied = command.to_owned();
        let copy = press("setup-copy", name, copy, move |_: &mut Snowkite, tx: &mut Tx| {
            tx.copy_then(copied.clone(), |app: &mut Snowkite, answer, tx| {
                if answer.is_ok() {
                    app.onboarding.setup.copied = true;
                    tx.announce(t().onboarding.check.copied, LiveRegion::Polite);
                }
            });
        });
        let code = text(command.to_owned())
            .font(TextStyle::new(11.5, sizes::REGULAR).lh(17.0).mono())
            .color(c.text)
            .truncate()
            .min_w(0.0)
            .shrink()
            .help_when_truncated(command.to_owned());
        row()
            .h(30.0)
            .max_w_full()
            .min_w(0.0)
            .shrink()
            .pl(10.0)
            .pr(6.0)
            .gap(8.0)
            .items_center()
            .radius(sizes::RADIUS_MD)
            .fill(c.canvas)
            .border(1.0, c.tint_2)
            .child(code)
            .child(copy.shrink_by(0.0))
    }

    /// The button of a row; `done`: it was pressed.
    fn allow(&self, key: &str, name: &'static str, done: bool, busy: bool, pressed: fn(&mut Snowkite, &mut Tx)) -> El {
        let c = &self.theme.colors;
        let (ground, ink) = if done { (c.reply_soft, c.reply) } else { (c.accent, c.accent_text) };
        let mut body = row().h(30.0).px(12.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).fill(ground).shrink_by(0.0);
        if done {
            body = body.border(1.0, c.reply.alpha(0.25)).child(icons::sized(icons::check(), 14.0).color(ink));
        }
        let body = body.child(text(name).font(font(HINT, sizes::MEDIUM)).color(ink).a11y_hidden()).focus_ring(2.0, 2.0, look::RING.color());
        let body = if busy { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
        headless::Button::new(body.key(key.to_owned())).label(name).disabled(busy).on_press(pressed).build()
    }

    // The folders

    fn folders(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.folders;
        let setup = &self.app.onboarding.setup;
        let note = |words: &'static str| said(words, HINT, c.text_muted).wrap().px(10.0).py(8.0);
        let head = self.head(Some(self.icon_orb(icons::folder())), 24.0, words.title.to_owned(), words.lead.to_owned());
        let mut card = self.card(CARD).padding(6.0);
        if self.app.state.store.roots_locked() {
            let rows = self.facts.roots.iter().enumerate().map(|(at, root)| self.folder(at, root, "", true));
            return col().child(head).child(card.child(note(words.locked)).children(rows));
        }
        let found = self.app.state.store.root_suggestions();
        if found.is_none() {
            card = card.child(note(words.searching));
        }
        let projects = |folder: &RootSuggestion| if folder.projects < 0 { words.added.to_owned() } else { (words.projects)(folder.projects as f64) };
        let known = found.unwrap_or_default();
        let added = self.draft.added.iter().filter(|folder| !known.iter().any(|one| one.path == **folder)).map(|folder| (folder.as_str(), words.added.to_owned()));
        let listed = known.iter().map(|folder| (folder.path.as_str(), projects(folder))).chain(added);
        let rows = listed.enumerate().map(|(at, (folder, detail))| self.folder(at, folder, &detail, false));
        let most = (19.0 * REM).min((self.room.height + TOP + FOOT) * 0.38);
        card = card.child(col().key("setup-folders").w_full().max_h(most).scroll(ScrollSpec::default()).child(col().w_full().children(rows)));
        let plus = icons::sized(icons::plus(), 16.0).color(c.text_muted);
        let line = row().w_full().h(42.0).pl(12.0).pr(10.0).gap(12.0).items_center().child(plus);
        let add = if setup.typing {
            let code = TextStyle::new(HINT, sizes::REGULAR).lh(HINT * 1.5).mono();
            let field = TextField::input(&setup.path, code)
                .key("setup-path")
                .label(words.add)
                .placeholder(words.path_placeholder, c.text_faint)
                .on_edit(|app: &mut Snowkite| &mut app.onboarding.setup.path)
                .on_submit(setup::add_typed)
                .on_key(|app: &mut Snowkite, event, tx| {
                    let leaves = event.key == Key::Escape;
                    if leaves {
                        setup::stop_typing(app, tx);
                    }
                    leaves
                });
            line.child(field.build().color(c.text).no_focus_ring().grow(1.0).min_w(0.0))
        } else {
            let name = text(words.add).font(font(13.0, sizes::REGULAR)).color(c.text_muted).group_color(c.text).a11y_hidden();
            press("setup-add", words.add, line.hover_group().radius(10.0).child(name), setup::ask_folder)
        };
        card = card.child(col().w_full().pt(4.0).child(el().w_full().h(1.0).fill(c.tint_2)).child(add));
        if setup.failed {
            card = card.child(note(words.browse_failed).role("alert"));
        }
        if setup.missing {
            let french = snowkite_core::words::language() == "fr";
            card = card.child(note(if french { "Il n’y a pas de dossier à ce chemin." } else { "There is no folder at this path." }).role("alert"));
        }
        let why = self.facts.roots.is_empty().then(|| said(words.need_one, HINT, c.text_muted).wrap().align(Align::Center).pt(14.0).role("status"));
        col().child(head).child(card).children(why)
    }

    fn folder(&self, at: usize, folder: &str, detail: &str, locked: bool) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.folders;
        let on = self.facts.roots.iter().any(|root| root == folder);
        let home = self.facts.home == folder;
        let path = folder.to_owned();
        let tile = el().size(18.0, 18.0).center().radius(5.0);
        let tile = if on { tile.fill(c.accent).child(icons::sized(icons::check(), 12.0).color(c.accent_text)) } else { tile.border(1.5, c.tint_4) };
        let tile = tile.cursor(Cursor::Pointer).focus_ring(2.0, 2.0, look::RING.color());
        let toggled = path.clone();
        let check = headless::Button::new(tile.key(format!("setup-folder-{at}"))).label(folder).disabled(locked);
        let check = check.on_press(move |app: &mut Snowkite, tx: &mut Tx| setup::toggle_folder(app, &toggled, tx)).build().role("checkbox").checked(on);
        let name = text(home_relative(folder)).font(TextStyle::new(HINT, sizes::MEDIUM).lh(HINT * 1.5).mono()).color(c.text).truncate().w_full().help(folder.to_owned());
        let mut names = col().grow(1.0).min_w(0.0).child(name);
        if !detail.is_empty() {
            names = names.child(said(detail, 12.0, c.text_muted).pt(2.0));
        }
        let mut line = row().key(format!("setup-row-{at}")).w_full().padding(10.0).gap(12.0).items_center().radius(10.0).hover_group().hover_fill(c.tint_1);
        line = line.child(check).child(el().w(28.0).center().child(icons::sized(icons::folder(), 20.0).color(c.text_muted))).child(names);
        if !locked {
            let name = if home { words.is_default } else { words.make_default };
            let body = row().px(8.0).py(3.0).radius(sizes::RADIUS_SM).shrink_by(0.0);
            let body = if home { body.fill(c.tint_2).border(1.0, c.tint_2) } else { body };
            let body = body.child(said(name, 11.5, if home { c.text } else { c.text_faint }).group_color(if home { c.text } else { c.text_muted }).a11y_hidden());
            line = line.child(press(format!("setup-home-{at}"), &format!("{name}, {folder}"), body, move |app: &mut Snowkite, tx: &mut Tx| setup::default_folder(app, &path, tx)));
        }
        line
    }

    // The permissions

    fn work(&self, layer: &mut Vec<El>) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.work;
        let head = self.head(Some(self.icon_orb(icons::tune())), 24.0, words.title.to_owned(), words.lead.to_owned());
        let modes = self.facts.modes.iter().map(|mode| self.mode(*mode));
        let modes = if self.room.narrow { col().w_full().max_w(CARD) } else { row().w(WIDE).items_stretch() }.gap(12.0).role("radiogroup").label(words.title).children(modes);
        let agent = self.facts.agent();
        let name = setup::name_of(self.app, agent);
        let hint = if agent == "claude" { words.model_hint.to_owned() } else { (words.agent_model_hint)(&name) };
        let model = if agent == "claude" { self.models() } else { self.agent_model(agent, &name, layer) };
        let isolate = switch("setup-isolate", words.isolate, self.draft.isolate != Isolate::Never)
            .on_change(|app: &mut Snowkite, on, tx: &mut Tx| setup::edit(app, tx, |draft| draft.isolate = if on { Isolate::Busy } else { Isolate::Never }));
        let line = |line: El| line.px(16.0).py(14.0);
        let card = self.card(if self.room.narrow { CARD } else { WIDE });
        let card = card.child(line(self.row(words.model, &hint, Some(model)))).child(el().w_full().h(1.0).fill(c.tint_2)).child(line(self.row(
            words.isolate,
            words.isolate_hint,
            Some(isolate.build(self.theme)),
        )));
        col().child(head).child(modes).child(col().w_full().items_center().pt(14.0).child(card))
    }

    fn mode(&self, mode: AskMode) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.work;
        let codex = self.facts.agent() == "codex";
        let (icon, title, said_of) = match mode {
            AskMode::Manual => (icons::hand(), words.modes.manual.title, if codex { words.codex_modes.manual } else { words.modes.manual.text }),
            AskMode::AcceptEdits => (icons::pencil(), words.modes.accept_edits.title, words.modes.accept_edits.text),
            AskMode::Auto => (icons::guard(), words.modes.auto.title, if codex { words.codex_modes.auto } else { words.modes.auto.text }),
        };
        let on = self.facts.mode == mode;
        let (tile, ink) = if on { (c.accent, c.accent_text) } else { (c.tint_1, c.text_muted) };
        let tile = el().size(34.0, 34.0).center().radius(9.0).fill(tile).border(1.0, if on { Color::TRANSPARENT } else { c.tint_2 }).child(icons::sized(icon, 16.0).color(ink));
        let mut name = row()
            .gap(8.0)
            .items_center()
            .child(text(title).font(font(14.0, sizes::SEMIBOLD)).color(if on { c.text } else { c.text_muted }).group_color(c.text).truncate().shrink().min_w(0.0));
        if mode == AskMode::Auto {
            let tag = text(words.recommended).font(TextStyle::new(11.0, sizes::MEDIUM).lh(16.5)).color(c.text_muted);
            name = name.child(row().px(6.0).py(2.0).radius(5.0).fill(c.tint_2).shrink_by(0.0).child(tag));
        }
        let mut body = col().padding(16.0).radius(14.0).hover_group().fill(if on { c.canvas } else { c.nav }).hover_fill(c.canvas).box_shadow(if on {
            inset(1.5, c.accent)
        } else {
            inset(1.0, c.tint_2)
        });
        body = if self.room.narrow { body.w_full() } else { body.grow(1.0).flex_basis(0.0).min_w(0.0) };
        if on {
            body = body.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 4.0, color: c.accent.alpha(0.14), inset: false });
        }
        let under = if self.room.narrow { 12.0 } else { 22.0 };
        let content = col().w_full().child(tile).child(name.pt(under)).child(said(said_of, HINT, c.text_muted).wrap().pt(6.0));
        let choose = move |app: &mut Snowkite, tx: &mut Tx| setup::edit(app, tx, |draft| draft.mode = mode);
        radio(format!("setup-mode-{}", setup::mode_name(mode)), title, on, body.child(content.a11y_hidden()), choose).description(said_of)
    }

    fn models(&self) -> El {
        let c = &self.theme.colors;
        let known = &self.app.state.store.home(None).models;
        let choices = setup::MODELS.map(|model| {
            let name = known.iter().find(|one| one.value == model).map_or_else(|| capitalized(model), |one| one.label.clone());
            let on = self.draft.model == model;
            let body = row().h(28.0).px(12.0).items_center().radius(7.0).hover_group();
            let body = if on { body.fill(c.tint_3).border(1.0, c.tint_3) } else { body };
            let body = body.child(said(name.clone(), HINT, if on { c.text } else { c.text_muted }).group_color(c.text).a11y_hidden());
            radio(format!("setup-model-{model}"), &name, on, body, move |app: &mut Snowkite, tx: &mut Tx| setup::edit(app, tx, |draft| model.clone_into(&mut draft.model)))
        });
        row().padding(3.0).radius(9.0).fill(c.tint_1).border(1.0, c.tint_2).shrink_by(0.0).role("radiogroup").label(t().onboarding.work.model).children(choices)
    }

    fn agent_model(&self, agent: &str, name: &str, layer: &mut Vec<El>) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.work;
        let own = (words.agent_default)(name);
        let models = self.app.state.store.home(None).worker_details.get(agent).map(|details| details.models.as_slice()).unwrap_or_default();
        if models.is_empty() {
            return said(own, HINT, c.text).shrink_by(0.0);
        }
        let options = std::iter::once(Opt::new("", own)).chain(models.iter().map(|model| Opt::new(&model.id, &model.name))).collect();
        let chosen = self.draft.agent_models.get(agent).map_or("", String::as_str);
        let open = self.app.onboarding.setup.list == Some(List::Model);
        let agent = agent.to_owned();
        let list = select("setup-agent-model", words.model, options, Some(chosen), open)
            .tall()
            .on_open(|app: &mut Snowkite, open, _: &mut Tx| app.onboarding.setup.list = open.then_some(List::Model))
            .on_choose(move |app: &mut Snowkite, id, tx: &mut Tx| {
                setup::edit(app, tx, |draft| {
                    draft.agent_models.insert(agent.clone(), id.to_owned());
                });
            });
        row().w(200.0).shrink_by(0.0).child(list.build(self.theme, layer))
    }

    // The notifications

    fn notify(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.notify;
        let allowed = self.app.onboarding.setup.allowed;
        let head = self.head(Some(self.desk()), 30.0, words.title.to_owned(), words.lead.to_owned());
        let allow = self.allow("setup-allow", if allowed { words.allowed } else { words.allow }, allowed, false, |app, tx| {
            app.onboarding.setup.allowed |= setup::send(app, &ClientMessage::TestNotification, tx);
        });
        let sound = switch("setup-sound", words.sound, !self.app.state.desk.ui().muted).on_change(|app: &mut Snowkite, _, tx: &mut Tx| app.act(tx, |desk| desk.toggle_sound()));
        let line = |line: El| line.px(16.0).py(14.0);
        let card = self
            .card(CARD)
            .child(line(self.row(words.notifications, words.notifications_hint, Some(allow))))
            .child(el().w_full().h(1.0).fill(c.tint_2))
            .child(line(self.row(words.sound, words.sound_hint, Some(sound.build(self.theme)))));
        col().child(head).child(card)
    }

    /// A screen where a notification comes in, for the eye only.
    fn desk(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.notify.sample;
        let ground = [(0.0, look::DESK[0].color()), (0.7, look::DESK[1].color())];
        let icon = el().size(34.0, 34.0).center().radius(9.0).linear_gradient(std::f32::consts::PI, [(0.0, look::NOTE_ICON[0].color()), (1.0, look::NOTE_ICON[1].color())]);
        let icon = icon.border(1.0, Color::WHITE.alpha(0.11)).child(marks::snowkite(18.0).color(look::MARK.color()));
        let title = text(words.title).font(font(HINT, sizes::SEMIBOLD)).color(look::MARK.color()).truncate().min_w(0.0).shrink();
        let title = row().w_full().justify_between().gap(8.0).child(title).child(said(words.when, 11.0, look::NOTE_WHEN.color()));
        let body = text(words.text).font(TextStyle::new(12.0, sizes::REGULAR).lh(16.8)).color(look::NOTE_TEXT.color()).wrap().pt(3.0);
        let action = |words: &'static str| row().px(10.0).py(4.0).radius(sizes::RADIUS_SM).fill(Color::WHITE.alpha(0.11)).child(said(words, 11.5, look::MARK.color()));
        let actions = row().gap(6.0).pt(12.0).child(action(words.reply)).child(action(words.open));
        let note = row().w(300.0).padding(12.0).gap(10.0).items_start().radius(14.0).fill(look::NOTE.color()).border(1.0, Color::WHITE.alpha(0.11));
        let note = note.box_shadow(Shadow { x: 0.0, y: 10.0, blur: 40.0, spread: 0.0, color: Color::BLACK.alpha(0.5), inset: false });
        let note = note.child(icon).child(col().grow(1.0).min_w(0.0).child(title).child(body).child(actions));
        let away = if self.app.onboarding.setup.note { 0.0 } else { 340.0 };
        let note = note.pin(None, Some(36.0), Some(12.0), None).offset(away, 0.0).offset_motion(sizes::ease(0.7));
        el().w_full()
            .max_w(CARD)
            .h(if self.room.small { 144.0 } else { 176.0 })
            .radius(sizes::RADIUS_XL)
            .clip_rounded(sizes::RADIUS_XL)
            .radial_gradient([0.7, 0.0], [CARD * 0.8, 176.0 * 1.2], ground)
            .child(el().absolute(0.0, 0.0).w_full().h(24.0).fill(Color::BLACK.alpha(0.18)))
            .child(note)
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_XL).border(1.0, c.tint_2))
            .inert()
            .a11y_hidden()
    }

    fn launch(&self) -> El {
        let words = &t().onboarding.launch;
        col().child(self.head(Some(self.icon_orb(icons::check())), 24.0, words.title.to_owned(), words.lead.to_owned()))
    }
}

/// The light that runs round what is being looked at.
fn light() -> [(f32, Color); 5] {
    let [tail, head] = look::FIBRE.map(look::Ink::color);
    [(0.0, head.alpha(0.0)), (0.72, head.alpha(0.0)), (0.8, tail), (0.88, head), (0.92, head.alpha(0.0))]
}
