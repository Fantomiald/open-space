//! What the editor draws: the parts on the left, the form, and what the automation will do on the right.

use rune::{Color, Cursor, Cx, El, ScrollPos, ScrollSpec, Shadow, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{capitalized, folder_name, home_relative};
use snowkite_core::protocol::{
    AccountInfo, AccountsBrowser, ClientMessage, Effort, PermissionMode, Preferences, RunPlace, SpawnedPolicy, Trigger, TriggerInput, TriggerKind, TriggerScript,
};
use snowkite_core::rules::places::{DEFAULT_MAX_LIVE, shared_places};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::triggers::{ALL_PLUGINS, MAX_HOOK_RUNS, no_restrict};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::{mode_label, models};
use snowkite_core::state::teams::agents::{agent_name, run_options};
use snowkite_core::state::teams::triggers::Schedule;
use snowkite_core::state::teams::triggers::{SCRIPT_ONLY, folder_choices, schedule_of, starts_changed, with_condition};
use snowkite_core::words::t;

use super::draft::{Draft, error_words, proposed};
use super::fields::Text;
use super::{Ui, counted, create, edit_of, edited, history, kept, keys, schedule, script, send, try_hook, typed};
use crate::icons::marks::{ChatApp, chat_app};
use crate::kit::shown::{copy_button, copyable, save_note};
use crate::kit::{Button, Choice, Field, NumberField, Opt, Tone, digits, icon_button, over, ring, segmented, select, switch};
use crate::screens::automations::board;
use crate::screens::automations::board::clock::Clock;
use crate::screens::menus::{FolderPickerProps, Item, MenuItems, folder_picker, menu_under};
use crate::screens::shared::marks::{agent_choices, agent_models, agent_select, offers_agents};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What scrolls: the form.
pub const BODY: &str = "auto-form";
/// A title above this line, in points from the top of the form, is the one of the part being read.
const LINE: f32 = 72.0;
/// The runs at once of a webhook, when it has no number of its own.
const RUNS: u64 = 3;
/// In a window no wider than these, what it will do is not shown, then the parts are over the form.
const ROOMY: f32 = 1120.0;
const NARROW: f32 = 960.0;
/// How wide a list is, beside the words of its row.
const CONTROL: f32 = 208.0;
const MEDIUM: TextStyle = TextStyle { weight: sizes::MEDIUM, ..sizes::BODY };

const MODES: [PermissionMode; 4] = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
const PLACES: [&str; 3] = ["new", "worktree", "same"];
const SPAWNED: [SpawnedPolicy; 3] = [SpawnedPolicy::Close, SpawnedPolicy::Hide, SpawnedPolicy::Keep];
const FAMILIES: [&str; 4] = ["opus", "sonnet", "haiku", "fable"];
/// What a run may do without asking, by the names of the shortcuts (`ALLOW_PRESETS` of `shared/triggers.ts`).
const PRESETS: [(&str, &[&str]); 6] = [
    ("read", &["Read", "Grep", "Glob"]),
    ("edit", &["Edit", "Write"]),
    ("test", &["Bash(npm test *)", "Bash(npm run *)"]),
    ("commit", &["Bash(git add *)", "Bash(git commit *)"]),
    ("push", &["Bash(git push *)"]),
    ("pullRequest", &["Bash(gh pr create *)"]),
];

/// A part of the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    What,
    When,
    How,
    Rules,
    Restrict,
    Options,
}

impl Section {
    fn id(self) -> &'static str {
        match self {
            Self::What => "what",
            Self::When => "when",
            Self::How => "how",
            Self::Rules => "rules",
            Self::Restrict => "restrict",
            Self::Options => "options",
        }
    }

    fn key(self) -> String {
        format!("auto-part-{}", self.id())
    }
}

/// What the form is drawn from.
pub struct Form<'a> {
    pub app: &'a Snowkite,
    pub ui: &'a Ui,
    pub input: &'a TriggerInput,
    pub theme: &'a Theme,
    pub clock: Clock<'static>,
    draft: &'a Draft,
    /// the one that exists
    trigger: Option<&'a Trigger>,
    /// the lists that are open
    layer: Vec<El>,
}

/// It starts a session of its own: neither a pipeline nor a script run alone.
fn agentic(input: &TriggerInput) -> bool {
    input.team.is_empty() && !only(input)
}

fn only(input: &TriggerInput) -> bool {
    input.script.as_ref().is_some_and(|script| script.only)
}

/// The parts there are to fill, in their order.
fn sections(app: &Snowkite, input: &TriggerInput, exists: bool) -> Vec<Section> {
    let agentic = agentic(input);
    let bots = !app.state.teams.automations().messengers.is_empty();
    let mut parts = vec![Section::What, Section::When];
    if agentic {
        parts.push(Section::How);
    }
    // the keys a script gets, for one with no session of its own to give them to
    if agentic || (exists && input.script.is_some()) {
        parts.push(Section::Rules);
    }
    if agentic && provider_can(input.provider.as_deref(), Capability::Restrict) {
        parts.push(Section::Restrict);
    }
    // a script run alone only has its bots to set among the alerts
    if input.team.is_empty() && (!only(input) || bots) {
        parts.push(Section::Options);
    }
    parts
}

/// Whether the open editor has the row to try the webhook.
pub fn may_try(app: &Snowkite) -> bool {
    app.editor.draft().is_some_and(|draft| draft.input.kind == TriggerKind::Webhook && agentic(&draft.input))
}

/// The form scrolled: the last part whose title is above a line near its top is the one read, the last one at the end.
fn scrolled(app: &mut Snowkite, at: ScrollPos, tx: &mut Tx) {
    let Some(parts) = app.editor.draft().map(|draft| sections(app, &draft.input, draft.id.is_some())) else { return };
    if at.max[1] > 0.0 && at.offset[1] >= at.max[1] - 4.0 {
        kept(app).at = parts.last().copied().unwrap_or_default();
        return;
    }
    tx.read_presented(BODY, move |app: &mut Snowkite, form, tx: &mut Tx| {
        let Some(([_, top, ..], _)) = form else { return };
        kept(app).at = Section::What;
        for part in parts {
            tx.read_presented(part.key(), move |app: &mut Snowkite, title, _: &mut Tx| {
                if title.is_some_and(|([_, y, ..], _)| y <= top + LINE) {
                    kept(app).at = part;
                }
            });
        }
    });
}

/// "claude-opus-5" gives "Opus".
fn family_of(model: &str) -> String {
    let lower = model.to_lowercase();
    capitalized(FAMILIES.into_iter().find(|family| lower.contains(family)).unwrap_or(model))
}

/// A folder as the page names it.
fn folder_words(path: &str) -> String {
    let short = home_relative(path);
    if short.is_empty() { folder_name(path).to_owned() } else { short }
}

fn kind_icon(kind: &TriggerKind) -> El {
    if *kind == TriggerKind::Webhook { icons::webhook() } else { icons::clock() }
}

fn tile(icon: El, theme: &Theme) -> El {
    let c = &theme.colors;
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    row().size(28.0, 28.0).center().radius(sizes::RADIUS_MD).fill(c.node).box_shadow(edge).child(icons::sized(icon, sizes::ICON_SM).color(c.text_secondary))
}

fn card(app: &Snowkite, key: &str, fill: Color) -> El {
    let card = col().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(1.0, app.look.theme.colors.border);
    app.look.flat_pane(card, key, fill)
}

pub fn heading(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(sizes::LABEL).color(theme.colors.text_muted).role("heading")
}

/// A part of the form, under a line unless it is the first.
pub fn part(key: &str, name: &str, theme: &Theme, first: bool) -> El {
    let part = col().key(key.to_owned()).w_full().pt(16.0).pb(6.0).gap(4.0).role("region").label(name.to_owned());
    if first { part } else { part.mt(8.0).border_sides([1.0, 0.0, 0.0, 0.0], theme.colors.tint_2) }
}

/// Rows with a hairline between them.
pub fn lined(rows: Vec<El>, theme: &Theme) -> Vec<El> {
    let last = rows.len().saturating_sub(1);
    let line = |row: El, at: usize| if at < last { row.border_sides([0.0, 0.0, 1.0, 0.0], theme.colors.tint_1) } else { row };
    rows.into_iter().enumerate().map(|(at, row)| line(row, at)).collect()
}

/// A setting: its title, what it does, and its control beside them or, `wide`, under them.
struct Row<'a> {
    key: &'static str,
    title: &'a str,
    hint: Option<&'a str>,
    extra: Option<String>,
    wide: bool,
}

impl<'a> Row<'a> {
    fn new(key: &'static str, title: &'a str, hint: &'a str) -> Self {
        Self { key, title, hint: Some(hint).filter(|hint| !hint.is_empty()), extra: None, wide: false }
    }

    fn wide(key: &'static str, title: &'a str, hint: &'a str) -> Self {
        Self { wide: true, ..Self::new(key, title, hint) }
    }

    fn build(self, control: El, theme: &Theme) -> El {
        let c = &theme.colors;
        let hint = |words: &str| text(words.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.45)).color(c.text_muted).wrap().w_full();
        let words = col().grow(1.0).min_w(0.0).gap(2.0).child(text(self.title.to_owned()).font(MEDIUM).color(c.text).wrap());
        let words = words.children(self.hint.map(hint)).children(self.extra.as_deref().map(hint));
        let body = |line: El| line.key(format!("auto-row-{}", self.key)).w_full().py(10.0);
        if self.wide {
            return body(col()).gap(4.0).child(row().w_full().child(words)).child(col().w_full().gap(8.0).child(control));
        }
        body(row()).gap(16.0).items_center().child(words).child(row().justify_end().child(control))
    }
}

fn sized(width: f32, control: El) -> El {
    col().w(width).child(control)
}

pub fn editor(app: &Snowkite, draft: &Draft, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let trigger = draft.id.as_ref().and_then(|id| app.state.teams.automations().triggers.iter().find(|trigger| trigger.id == *id));
    let mut form = Form { app, ui: &app.editor.ui, input: &draft.input, theme, clock: Clock::at(app, app.editor.now), draft, trigger, layer: vec![] };
    let parts = sections(app, form.input, trigger.is_some());
    let width = cx.window_width();
    let body = form.body(&parts, cx);
    let steps = form.steps(&parts, width <= NARROW, width > ROOMY);
    let editing = card(app, "editor-main", theme.colors.work).grow(1.0).min_w(0.0).min_h(0.0).child(form.head()).child(body);
    let page = if width <= NARROW { col().child(steps).child(editing.w_full()) } else { row().child(steps).child(editing.h_full()) };
    let page = page.w_full().h_full().min_h(0.0).gap(sizes::GAP).children((width > ROOMY).then(|| form.preview()));
    over(page, form.layer)
}

impl Form<'_> {
    fn preferences(&self) -> Option<&Preferences> {
        self.app.state.store.preferences()
    }

    /// A field of the draft, dressed as asked.
    pub fn field(&self, what: Text, label: &str, dress: impl FnOnce(Field) -> Field) -> El {
        let mut typing = self.ui.texts.get(&what).cloned().unwrap_or_default();
        typing.follow(&what.read(self.input));
        let mut field =
            Field::new(what.key(), label, &typing.edit).on_edit(move |app: &mut Snowkite| edit_of(app, what)).on_change(move |app: &mut Snowkite, tx| typed(app, what, tx));
        if what.steps().is_some() {
            field = field.on_key(move |app: &mut Snowkite, event, tx| counted(app, what, event, tx)).on_blur(move |app: &mut Snowkite, _| {
                if let Some(typing) = kept(app).texts.get_mut(&what) {
                    typing.left();
                }
            });
        }
        dress(field).build(self.theme)
    }

    pub fn select(&mut self, key: &'static str, label: &str, options: Vec<Opt>, chosen: &str, choose: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static) -> El {
        select(key, label, options, Some(chosen), self.ui.select == Some(key))
            .on_open(move |app: &mut Snowkite, open, _| kept(app).select = open.then_some(key))
            .on_choose(choose)
            .build(self.theme, &mut self.layer)
    }

    fn switch(&self, key: &str, label: &str, on: bool, set: impl Fn(&mut TriggerInput, bool) + 'static) -> El {
        switch(key, label, on).on_change(move |app: &mut Snowkite, on, tx| edited(app, |input| set(input, on), tx)).build(self.theme)
    }

    fn title(&self, section: Section) -> &'static str {
        let groups = &t().automata.triggers.groups;
        match section {
            Section::What => groups.what,
            Section::When => groups.when,
            Section::How => groups.how,
            Section::Rules if !agentic(self.input) => t().automata.triggers.fields.keys,
            Section::Rules => groups.rules,
            Section::Restrict => groups.restrict,
            Section::Options => groups.options,
        }
    }

    /// The pipeline it starts, while it is there.
    fn team(&self) -> Option<&str> {
        self.app.state.teams.pipelines().teams.iter().find(|team| team.id == self.input.team).map(|team| team.input.name.as_str())
    }

    /// The agent and the model of its session.
    fn runs_on(&self) -> String {
        let input = self.input;
        match &input.provider {
            Some(provider) => [agent_name(provider, self.preferences()), input.model.clone()].into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" "),
            None => {
                let usual = self.preferences().and_then(|preferences| preferences.model.as_deref()).filter(|model| !model.is_empty()).unwrap_or("Claude");
                family_of(if input.model.is_empty() { usual } else { &input.model })
            }
        }
    }

    /// What a part says of itself in the list of parts.
    fn summary(&self, section: Section) -> String {
        let (input, words, state) = (self.input, &t().automata.board, self.app.state.teams.automations());
        let joined = |parts: Vec<String>, with: &str| parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(with);
        match section {
            Section::What => {
                let place = if input.team.is_empty() { folder_words(&input.cwd) } else { self.team().unwrap_or_default().to_owned() };
                joined(vec![input.name.trim().to_owned(), place], ", ")
            }
            Section::When => self.clock.schedule(input),
            Section::How => joined(vec![self.runs_on(), input.effort.as_str().to_owned(), mode_label(input.permission_mode.clone(), true).to_owned()], " · "),
            Section::Rules if !agentic(input) => self.trigger.map_or_else(String::new, |trigger| {
                let linked = state.links.get(&trigger.id).into_iter().flatten().map(|link| link.name.clone());
                linked.chain(state.keys.get(&trigger.id).into_iter().flatten().cloned()).collect::<Vec<_>>().join(", ")
            }),
            Section::Rules => (words.detail.tools_count)(input.allowed_tools.len() as f64),
            Section::Restrict => {
                let off = &input.restrict;
                let count = off.plugins.len() + off.mcp_servers.len() + off.claude_md.len() + off.skills.len() + off.tools.len() + usize::from(off.auto_memory_off);
                if count == 0 { words.editor.nothing_off.to_owned() } else { (words.editor.off)(count as f64) }
            }
            Section::Options => {
                let bots: Vec<&str> = state.messengers.iter().filter(|bot| input.messengers.contains(&bot.id)).map(|bot| bot.name.as_str()).collect();
                if bots.is_empty() { words.editor.nobody.to_owned() } else { bots.join(", ") }
            }
        }
    }

    /// The parts, each with what is chosen in it.
    fn steps(&self, parts: &[Section], narrow: bool, roomy: bool) -> El {
        let c = &self.theme.colors;
        let reached = parts.iter().position(|part| *part == self.ui.at).unwrap_or_default();
        let steps = parts.iter().copied().enumerate().map(|(at, part)| {
            let (on, done) = (part == self.ui.at, self.trigger.is_none() && at < reached);
            let edge = |color| Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true };
            let mark = row().size(22.0, 22.0).center().radius(11.0);
            let mark = if done {
                mark.fill(c.reply.alpha(0.14)).child(icons::sized(icons::check(), sizes::ICON_XS).color(c.reply))
            } else {
                let number = digits(text((at + 1).to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM))).color(if on { c.text } else { c.text_muted });
                mark.box_shadow(edge(if on { c.tint_4 } else { c.tint_3 })).child(number)
            };
            let (title, said) = (self.title(part), self.summary(part));
            let said = if said.is_empty() { "-".to_owned() } else { said };
            let mut words = col().min_w(0.0).gap(1.0).child(text(title).font(MEDIUM).color(c.text).truncate());
            if !narrow {
                words = words.grow(1.0).child(text(said.clone()).key("words").font(sizes::CAPTION).color(c.text_muted).truncate());
            }
            let body = row().key(format!("auto-step-{}", part.id())).min_h(if narrow { 36.0 } else { 44.0 }).px(8.0).py(6.0).gap(10.0).items_center();
            let body = if narrow { body } else { body.w_full() };
            let body = body.radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(mark).child(words.a11y_hidden());
            let body = if on { body.fill(c.tint_2) } else { body.hover_fill(c.tint_1) };
            let go = move |app: &mut Snowkite, tx: &mut Tx| {
                kept(app).at = part;
                tx.scroll_key_to(part.key(), 0.0);
            };
            let button = headless::Button::new(body.help_when_descendant_truncated("words", said.clone(), None)).label(title).description(said).on_press(go).build();
            if on { button.current(rune::Current::True) } else { button }
        });
        let list = if narrow { row().w_full().padding(4.0).scroll_x() } else { col().w_full().h_full().padding(8.0).scroll(ScrollSpec::default()) };
        let list = list.key("auto-steps").gap(2.0).role("navigation").label(t().automata.board.detail.tabs.settings).children(steps.collect::<Vec<_>>());
        let ground = card(self.app, "editor-steps", c.nav).child(list);
        if narrow { ground.w_full() } else { ground.w(if roomy { 224.0 } else { 192.0 }).h_full() }
    }

    fn head(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().automata.board.editor;
        let back = icon_button("auto-back", words.back, icons::chevron_left()).on_press(|app: &mut Snowkite, _: &mut Tx| board::edit(app, None));
        let name = match self.trigger {
            Some(trigger) if trigger.input.name.is_empty() => words.untitled,
            Some(trigger) => &trigger.input.name,
            None => words.add,
        };
        let name =
            text(name.to_owned()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).truncate().shrink().role("heading").help_when_truncated(name.to_owned());
        let error = self.app.state.teams.trigger_error();
        let note = self.trigger.map(|_| save_note("auto-saved", &self.draft.status(error), self.draft.just_saved(), self.theme));
        let line = row().key("auto-head").w_full().h(48.0).pl(6.0).pr(10.0).gap(10.0).items_center().fill(c.head).border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2);
        line.child(back.build(self.theme))
            .child(self.trigger.map_or_else(|| tile(icons::plus(), self.theme), |trigger| board::trigger_tile(self.app, trigger, 28.0, c.text_secondary, None)))
            .child(name)
            .child(text(self.title(self.ui.at)).font(sizes::SMALL).color(c.text_faint))
            .child(el().grow(1.0))
            .children(note)
    }

    fn body(&mut self, parts: &[Section], cx: &mut Cx<Snowkite>) -> El {
        let c = &self.theme.colors;
        let words = &t().automata.triggers;
        let problem = self.draft.problem.clone().or_else(|| self.app.state.teams.trigger_error().map(|error| error_words(error).to_owned()));
        let mut body: Vec<El> = Vec::new();
        for (at, part) in parts.iter().copied().enumerate() {
            let rows = match part {
                Section::What => self.what(cx),
                Section::When => self.when(),
                Section::How => self.how(),
                Section::Rules => self.rules(),
                Section::Restrict => self.restrict(),
                Section::Options => self.options(),
            };
            let title = self.title(part);
            body.push(self::part(&part.key(), title, self.theme, at == 0).child(heading(title, self.theme)).children(lined(rows, self.theme)));
        }
        let mut foot = None;
        if let Some(trigger) = self.trigger {
            body.extend(history::panel(self, &trigger.id));
            body.push(self.danger(&trigger.id));
        } else {
            let cancel = Button::new("auto-cancel", words.cancel_new).tone(Tone::Quiet).on_press(super::cancel).build(self.theme);
            let create = Button::new("auto-create", words.create).tone(Tone::Primary).busy(self.draft.is_asked()).on_press(create).build(self.theme);
            let line = row().key("auto-foot").w_full().h(56.0).px(24.0).gap(8.0).items_center().justify_end().border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2);
            foot = Some(line.child(cancel).child(create));
        }
        let problem = problem.map(|why| {
            let why = text(why).font(sizes::BODY).color(c.error).wrap().w_full();
            let ground = row().key("auto-problem").w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.error_soft).border(1.0, c.error);
            // outside what scrolls: it stays in sight, and nothing moves under the pointer
            col().w_full().px(24.0).pt(12.0).child(ground.role("alert").child(why))
        });
        let form = col().key(BODY).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).on_scroll_offset_state(scrolled);
        col().w_full().grow(1.0).min_h(0.0).children(problem).child(form.child(col().w_full().px(24.0).pb(20.0).children(body))).children(foot)
    }

    fn folder(&self, key: &'static str, own: bool, placeholder: String, cx: &mut Cx<Snowkite>) -> El {
        let value = move |input: &TriggerInput| if own { input.cwd.clone() } else { input.script.as_ref().map(|script| script.cwd.clone()).unwrap_or_default() };
        let props = move |app: &Snowkite| {
            let home = app.state.store.home(None);
            let mut directories = folder_choices(app.state.sessions(), &home.roots, |a, b| a.to_lowercase().cmp(&b.to_lowercase()));
            directories.extend(home.directories.iter().filter(|folder| !directories.contains(folder)).cloned().collect::<Vec<_>>());
            let value = app.editor.draft().map(|draft| value(&draft.input)).unwrap_or_default();
            FolderPickerProps { directories, value, placeholder: placeholder.clone(), field: true }
        };
        let edit = if own { &self.ui.folder } else { &self.ui.script_folder };
        let put = move |app: &mut Snowkite, folder: &str, tx: &mut Tx| {
            let folder = folder.to_owned();
            edited(
                app,
                |input| match (&mut input.script, own) {
                    (_, true) => input.cwd = folder,
                    (Some(script), false) => script.cwd = folder,
                    _ => {}
                },
                tx,
            );
        };
        // the shared field has no edge
        let c = &self.theme.colors;
        row().w_full().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line).padding(1.0).child(folder_picker(
            self.app,
            key,
            edit,
            props,
            if own { own_folder } else { script_folder },
            put,
            cx,
        ))
    }

    fn what(&mut self, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let words = &t().automata.triggers;
        let fields = &words.fields;
        let (theme, input) = (self.theme, self.input);
        let (only, piped) = (only(input), !input.team.is_empty());
        let mut rows = Vec::new();
        let name = self.field(Text::Name, fields.name, |field| field.placeholder(fields.name_placeholder));
        rows.push(Row::new("name", fields.name, fields.name_hint).build(sized(170.0, name), theme));

        let mut options = vec![Opt::new("", fields.a_session)];
        if piped && self.team().is_none() {
            options.push(Opt::new(&input.team, words.errors.team));
        }
        options.extend(self.app.state.teams.pipelines().teams.iter().map(|team| Opt::new(&team.id, &team.input.name)));
        options.push(Opt::new(SCRIPT_ONLY, fields.a_script));
        let chosen = if only { SCRIPT_ONLY } else { &input.team };
        let starts = self.select("auto-launches", fields.launches, options, chosen, |app, chosen, tx| {
            let folder = proposed(&app.state);
            edited(app, |input| *input = starts_changed(input, chosen, &folder), tx);
        });
        rows.push(Row::new("launches", fields.launches, fields.launches_hint).build(sized(CONTROL, starts), theme));

        if !piped {
            let root = home_relative(self.app.state.store.home(None).roots.first().map_or("", String::as_str));
            rows.push(Row::wide("folder", fields.folder, fields.folder_hint).build(self.folder("auto-folder", true, root, cx), theme));
        }
        if !only {
            let (title, hint, placeholder) =
                if piped { (fields.task, fields.task_hint, fields.task_placeholder) } else { (fields.prompt, fields.prompt_hint, fields.prompt_placeholder) };
            rows.push(Row::wide("prompt", title, hint).build(self.field(Text::Prompt, title, |field| field.placeholder(placeholder).rows(3, 16)), theme));
            let condition = switch("auto-condition", fields.condition, input.script.is_some()).on_change(|app: &mut Snowkite, on, tx| {
                let folder = proposed(&app.state);
                edited(app, |input| input.script = with_condition(input, on, &folder), tx);
            });
            rows.push(Row::new("condition", fields.condition, fields.condition_hint).build(condition.build(theme), theme));
        }
        if let Some(script) = &input.script {
            rows.extend(self.script(script, cx));
        }
        rows
    }

    /// Its script: the command and its time, the folder it runs in, and for a condition whether the run gets its output.
    fn script(&self, script: &TriggerScript, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let mut rows = vec![Row::wide("script", fields.script, if script.only { fields.script_hint } else { "" }).build(script::fields(self, &script.script), self.theme)];
        // a script run alone runs in the folder of the automation, above
        if !script.only || !script.cwd.is_empty() {
            let hint = if self.input.team.is_empty() { fields.script_folder_hint } else { fields.folder_hint };
            let folder = self.folder("auto-script-folder", false, home_relative(&self.input.cwd), cx);
            rows.push(Row::wide("script-folder", fields.script_folder, hint).build(folder, self.theme));
        }
        if !script.only {
            let give = self.switch("auto-give", fields.give, script.give, |input, give| {
                if let Some(script) = &mut input.script {
                    script.give = give;
                }
            });
            rows.push(Row::new("script-give", fields.give, fields.give_hint).build(give, self.theme));
        }
        rows
    }

    fn at_once(&self) -> Option<El> {
        let input = self.input;
        if input.kind != TriggerKind::Webhook || (agentic(input) && input.run_in == Some(RunPlace::Same)) {
            return None;
        }
        let fields = &t().automata.triggers.fields;
        let max = self.preferences().and_then(|preferences| preferences.max_live).and_then(|max| u32::try_from(max).ok()).unwrap_or(DEFAULT_MAX_LIVE);
        let shared = self.app.editor.shared.unwrap_or_else(|| shared_places(max));
        let mut row = Row::new("at-once", fields.at_once, fields.at_once_hint);
        row.extra = (input.at_once.unwrap_or(RUNS) > u64::from(shared)).then(|| (fields.at_once_above)(f64::from(shared)));
        let number = NumberField::new("auto-at-once", fields.at_once, &self.ui.at_once, input.at_once, 1..=u64::from(MAX_HOOK_RUNS), RUNS)
            .on_change(|app: &mut Snowkite| &mut kept(app).at_once, |app: &mut Snowkite, at_once, tx| edited(app, |input| input.at_once = at_once, tx));
        Some(row.build(number.build(self.theme), self.theme))
    }

    fn when(&mut self) -> Vec<El> {
        let words = &t().automata.triggers;
        let fields = &words.fields;
        let (theme, input) = (self.theme, self.input);
        let hooked = input.kind == TriggerKind::Webhook;
        let mut rows = Vec::new();
        let kinds = vec![Choice::new("cron", fields.cron).icon(icons::clock()), Choice::new("webhook", fields.webhook).icon(icons::webhook())];
        let kinds = segmented("auto-kind", fields.kind, kinds, Some(usize::from(hooked))).on_choose(|app: &mut Snowkite, at, tx| {
            edited(
                app,
                |input| {
                    if at == 1 {
                        input.kind = TriggerKind::Webhook;
                        return;
                    }
                    input.kind = TriggerKind::Cron;
                    if input.cron.is_empty() {
                        input.cron = snowkite_core::rules::triggers::default_trigger().cron;
                    }
                },
                tx,
            );
            let custom = app.editor.draft().is_some_and(|draft| schedule_of(&draft.input.cron) == Schedule::Custom);
            kept(app).custom = custom;
        });
        rows.push(Row::new("kind", fields.kind, fields.kind_hint).build(kinds.build(theme), theme));

        if !hooked {
            let next = match self.clock.next(input, self.clock.now) {
                None => fields.schedule_hint.to_owned(),
                Some(None) => fields.no_next.to_owned(),
                Some(Some(at)) => (fields.next)(&format!("{} {}", self.clock.long_day(at), self.clock.time(at))),
            };
            let schedule = schedule::field(self);
            rows.push(Row::wide("schedule", fields.schedule, &next).build(schedule, theme));
            let catch_up = self.switch("auto-catch-up", fields.catch_up, input.catch_up, |input, on| input.catch_up = on);
            rows.push(Row::new("catch-up", fields.catch_up, fields.catch_up_hint).build(catch_up, theme));
        }
        let once = self.switch("auto-once", fields.once, input.once, |input, on| input.once = on);
        rows.push(Row::new("once", fields.once, fields.once_hint).build(once, theme));
        if agentic(input) {
            rows.push(self.run_in());
            rows.push(self.spawned());
        } else {
            // a pipeline or a script has no time cap: the number stands with what starts it
            rows.extend(self.at_once());
        }
        if hooked {
            rows.extend(self.hook());
        }
        rows
    }

    /// Where each run works.
    fn run_in(&self) -> El {
        let words = &t().automata.run_in;
        let chosen = self.input.run_in.as_ref().map_or("new", RunPlace::as_str);
        let choices = PLACES.iter().map(|place| Choice::new(*place, words.options.get(place).unwrap_or_default())).collect();
        let control = segmented("auto-run-in", words.title, choices, PLACES.iter().position(|place| *place == chosen)).on_choose(|app: &mut Snowkite, at, tx| {
            edited(app, |input| input.run_in = PLACES.get(at).filter(|place| **place != "new").map(|place| RunPlace::from(*place)), tx);
        });
        Row::new("run-in", words.title, words.hints.get(chosen).unwrap_or_default()).build(control.build(self.theme), self.theme)
    }

    /// What becomes of the sessions its runs start themselves.
    fn spawned(&self) -> El {
        let words = &t().automata.spawned;
        let chosen = SPAWNED.iter().position(|policy| *policy == self.input.spawned);
        let hint = if self.input.spawned == SpawnedPolicy::Hide { format!("{} {}", words.hint, words.hide_hint) } else { words.hint.to_owned() };
        let choices = SPAWNED.iter().map(|policy| Choice::new(policy.as_str(), words.options.get(policy.as_str()).unwrap_or_default())).collect();
        let control = segmented("auto-spawned", words.title, choices, chosen).on_choose(|app: &mut Snowkite, at, tx| {
            edited(app, |input| input.spawned = SPAWNED.get(at).cloned().unwrap_or(SpawnedPolicy::Close), tx);
        });
        Row::new("spawned", words.title, &hint).build(control.build(self.theme), self.theme)
    }

    /// The address of its webhook, once it has one, and a try of it.
    fn hook(&self) -> Vec<El> {
        let words = &t().automata.triggers;
        let c = &self.theme.colors;
        let note = |words: &str| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap();
        let Some(trigger) = self.trigger.filter(|trigger| trigger.input.kind == TriggerKind::Webhook) else {
            let said = if self.trigger.is_some() { words.hook_saving } else { words.hook_after_create };
            return vec![Row::wide("hook", words.hook_url, "").build(note(said).w_full(), self.theme)];
        };
        let public = self.preferences().and_then(|preferences| preferences.hooks_address.as_deref()).filter(|address| !address.is_empty());
        let base = public.map_or_else(|| self.app.state.teams.automations().hook_base.clone(), |address| format!("{address}/hooks"));
        let address = format!("{base}/{}/{}", trigger.id, *trigger.token);
        let copy = copy_button("auto-hook-copy", &address, &self.ui.copied, |app: &mut Snowkite| &mut kept(app).copied);
        let mut shown = col().w_full().gap(8.0).child(copyable(&address, false, copy, self.theme));
        if public.is_none() {
            let go = |app: &mut Snowkite, tx: &mut Tx| {
                app.act(tx, |desk| {
                    desk.open_automata(false, None, None, false);
                    desk.open_settings(true, Some(SettingsSection::Connections), Some("hooksAddress"));
                });
            };
            let link = row().key("auto-hook-public").role("button").label(words.hook_go_public).w_fit().shrink().focusable(true).press_on_return().cursor(Cursor::Pointer);
            let link =
                ring(link, self.theme).border_sides([0.0, 0.0, 1.0, 0.0], c.accent).child(text(words.hook_go_public).font(sizes::SMALL).color(c.accent).a11y_hidden()).on_press(go);
            let link = row().child(link).child(note(".").a11y_hidden());
            shown = shown.child(row().w_full().flex_wrap().gap(4.0).child(note(words.hook_local_only.trim())).child(link));
        }
        let hint = if only(self.input) { words.hook_script_hint } else { words.hook_hint };
        let mut rows = vec![Row::wide("hook", words.hook_url, hint).build(shown, self.theme)];
        if agentic(self.input) {
            let id = trigger.id.clone();
            let body = Field::new(super::TRY, words.test_body, &self.ui.body).rows(3, 12).code().on_edit(|app: &mut Snowkite| &mut kept(app).body);
            let test = Button::new("auto-test", words.test).icon(icons::test()).on_press(move |app: &mut Snowkite, tx: &mut Tx| try_hook(app, &id, tx));
            let control = col().w_full().gap(8.0).child(body.build(self.theme)).child(row().w_full().justify_end().child(test.build(self.theme)));
            rows.push(Row::wide("test-body", words.test_body, words.test_body_hint).build(control, self.theme));
        }
        rows
    }

    fn how(&mut self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input, app) = (self.theme, self.input, self.app);
        let store = &app.state.store;
        let provider = input.provider.as_deref();
        let mut rows = Vec::new();
        if offers_agents(store, None, provider) {
            let choices = agent_choices(store, None, provider);
            let open = self.ui.select == Some("auto-agent");
            let agent = agent_select(
                "auto-agent",
                &choices,
                store.preferences(),
                provider,
                open,
                theme,
                &mut self.layer,
                |app: &mut Snowkite, open, _| kept(app).select = open.then_some("auto-agent"),
                |app: &mut Snowkite, provider, tx| edited(app, |input| on_provider(input, provider), tx),
            );
            rows.push(Row::new("agent", fields.agent, fields.agent_hint).build(sized(CONTROL, agent), theme));
        }

        let roles = app.state.teams.roles_in(input.cwd.trim());
        let mut options = vec![Opt::new("", fields.no_role)];
        if !input.role.is_empty() && !roles.iter().any(|role| role.name == input.role) {
            options.push(Opt::new(&input.role, &input.role));
        }
        options.extend(roles.iter().map(|role| {
            let option = Opt::new(&role.name, capitalized(&role.name.replace(['-', '_'], " ")));
            if role.description.is_empty() { option } else { option.detail(&role.description) }
        }));
        let role = self.select("auto-role", fields.role, options, &input.role, |app, role, tx| edited(app, |input| role.clone_into(&mut input.role), tx));
        let hint = if provider_can(provider, Capability::Roles) { fields.role_hint } else { fields.role_agent_note };
        rows.push(Row::new("role", fields.role, hint).build(sized(CONTROL, role), theme));

        let model = self.model();
        let hint = if provider.is_some() { fields.agent_model_hint } else { fields.model_hint };
        rows.push(Row::new("model", fields.model, hint).build(sized(CONTROL, model), theme));

        let (efforts, _) = run_options(store, provider);
        if !efforts.is_empty() {
            let names = &t().composer.tune.efforts;
            let mut options = vec![Opt::new("", fields.effort_default)];
            options.extend(efforts.iter().map(|effort| Opt::new(effort.as_str(), capitalized(names.get(effort.as_str()).unwrap_or(effort.as_str())))));
            let effort = self.select("auto-effort", fields.effort, options, input.effort.as_str(), |app, effort, tx| edited(app, |input| input.effort = Effort::from(effort), tx));
            rows.push(Row::new("effort", fields.effort, fields.effort_hint).build(sized(CONTROL, effort), theme));
        }
        let modes = MODES.iter().map(|mode| Opt::new(mode.as_str(), mode_label(mode.clone(), true))).collect();
        let mode = self
            .select("auto-mode", fields.mode, modes, input.permission_mode.as_str(), |app, mode, tx| edited(app, |input| input.permission_mode = PermissionMode::from(mode), tx));
        rows.push(Row::new("mode", fields.mode, fields.mode_hint).build(sized(CONTROL, mode), theme));

        if provider_can(provider, Capability::Chrome) {
            let named = |browser: &str| fields.browsers.get(browser).unwrap_or_default();
            let usual = store.preferences().and_then(|preferences| preferences.accounts_browser.as_ref()).map_or("shared", AccountsBrowser::as_str);
            let mut options = vec![Opt::new("", (fields.browser_default)(named(usual)))];
            options.extend(["shared", "chrome"].map(|browser| Opt::new(browser, named(browser))));
            let browser = self.select("auto-browser", fields.browser, options, input.browser.as_str(), |app, browser, tx| {
                let browser = if browser.is_empty() { AccountsBrowser::default() } else { AccountsBrowser::from(browser) };
                edited(app, |input| input.browser = browser, tx);
            });
            rows.push(Row::new("browser", fields.browser, fields.browser_hint).build(sized(CONTROL, browser), theme));
        }
        let accounts = app.state.accounts.accounts();
        if accounts.len() > 1 && provider_can(provider, Capability::Account) {
            let title = t().common.accounts.session;
            rows.push(Row::new("account", title, fields.account_hint).build(sized(CONTROL, self.account(accounts)), theme));
        }
        for (what, key, title, hint) in
            [(Text::MaxCost, "max-cost", fields.max_cost, fields.max_cost_hint), (Text::MaxMinutes, "max-minutes", fields.max_minutes, fields.max_minutes_hint)]
        {
            let number = self.field(what, title, |field| field.placeholder(fields.no_cap));
            rows.push(Row::new(key, title, hint).build(sized(88.0, number), theme));
        }
        rows.extend(self.at_once());
        rows
    }

    fn model(&mut self) -> El {
        let input = self.input;
        let choose = |app: &mut Snowkite, model: &str, tx: &mut Tx| edited(app, |input| model.clone_into(&mut input.model), tx);
        let Some(provider) = &input.provider else {
            let mut options: Vec<Opt> = models().into_iter().map(|(model, name)| Opt::new(model, name)).collect();
            // one the list does not have, named by another program
            if !models().iter().any(|(model, _)| *model == input.model) {
                options.push(Opt::new(&input.model, &input.model));
            }
            return self.select("auto-model", t().automata.triggers.fields.model, options, &input.model, choose);
        };
        let tune = &t().composer.tune;
        let named = agent_models(&self.app.state.store, None, provider);
        if named.is_empty() {
            return self.field(Text::Model, tune.model, |field| field.placeholder(tune.agent_default));
        }
        let mut options = vec![Opt::new("", tune.agent_default)];
        options.extend(named.iter().map(|model| Opt::new(&model.id, if model.name.is_empty() { &model.id } else { &model.name })));
        if !input.model.is_empty() && !named.iter().any(|model| model.id == input.model) {
            options.push(Opt::new(&input.model, &input.model));
        }
        self.select("auto-model", tune.model, options, &input.model, choose)
    }

    /// The Claude account its runs use.
    fn account(&self, accounts: &[AccountInfo]) -> El {
        let c = &self.theme.colors;
        let heading = t().common.accounts.session;
        let inherit = t().automata.triggers.fields.account_default;
        let name = accounts.iter().find(|account| stored(account) == self.input.account).map_or(inherit, account_name).to_owned();
        let trigger = row().role("button").label(format!("{heading}: {name}")).w_full().h(sizes::HEIGHT).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_MD);
        let trigger = trigger.fill(c.field).border(1.0, c.line).focusable(true).press_on_return().cursor(Cursor::Pointer);
        let trigger = trigger
            .child(icons::sized(icons::its_me(), sizes::ICON_SM).color(c.text_muted))
            .child(text(name.clone()).key("words").font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden())
            .child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(c.text_muted))
            .help_when_descendant_truncated("words", name, None);
        menu_under("auto-account", ring(trigger, self.theme), move |app: &Snowkite| {
            let words = &t().common.accounts;
            let picked = app.editor.draft().map(|draft| draft.input.account.clone()).unwrap_or_default();
            let row = |id: &str, name: &str| {
                let id = id.to_owned();
                Item::new(name).key(format!("auto-account-{id}")).radio(id == picked).on_select(move |app, tx| edited(app, |input| input.account.clone_from(&id), tx))
            };
            let menu = MenuItems::new(heading).group_label(heading).item(row("", inherit));
            let menu = app.state.accounts.accounts().iter().fold(menu, |menu, account| {
                let known = &account.claude;
                let said = if account.expired {
                    words.expired.to_owned()
                } else if known.logged_in {
                    [&known.plan, &known.email].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ")
                } else {
                    words.signed_out.to_owned()
                };
                let row = row(stored(account), account_name(account)).disabled(account.needs_sign_in());
                menu.item(if said.is_empty() { row } else { row.description(said) })
            });
            menu.separator()
                .item(Item::new(words.manage).key("auto-account-manage").on_select(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None))))
        })
    }

    /// Buttons that each stay on, on as many lines as it takes.
    fn presets(key: &str, name: &str, buttons: Vec<El>) -> El {
        row().key(key.to_owned()).role("group").label(name.to_owned()).w_full().flex_wrap().gap(8.0).children(buttons)
    }

    fn rules(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input) = (self.theme, self.input);
        let mut rows = Vec::new();
        if agentic(input) {
            let shortcuts = PRESETS.map(|(name, rules)| {
                let on = rules.iter().all(|rule| input.allowed_tools.iter().any(|each| each == rule));
                let toggle = move |app: &mut Snowkite, tx: &mut Tx| {
                    edited(
                        app,
                        |input| {
                            if on {
                                input.allowed_tools.retain(|rule| !rules.contains(&rule.as_str()));
                            } else {
                                let missing: Vec<_> = rules.iter().filter(|rule| !input.allowed_tools.iter().any(|each| each == *rule)).map(|rule| (*rule).to_owned()).collect();
                                input.allowed_tools.extend(missing);
                            }
                        },
                        tx,
                    );
                };
                Button::new(format!("auto-preset-{name}"), fields.preset.get(name).unwrap_or(name)).small().pressed(on).help(rules.join(", ")).on_press(toggle).build(theme)
            });
            let rules = self.field(Text::Rules, fields.rules, |field| field.placeholder(fields.rules_placeholder).rows(3, 12).code());
            let control = col().w_full().gap(12.0).child(Self::presets("auto-presets", fields.presets, shortcuts.into())).child(rules);
            rows.push(Row::wide("rules", fields.rules, fields.rules_hint).build(control, theme));

            let own = self.trigger.map(|trigger| trigger.id.as_str());
            let others = self.app.state.teams.automations().triggers.iter().filter(|other| Some(other.id.as_str()) != own);
            let others: Vec<El> = others
                .map(|other| {
                    let id = other.id.clone();
                    let toggle = move |app: &mut Snowkite, tx: &mut Tx| edited(app, |input| toggled(&mut input.may_start, &id), tx);
                    let button = Button::new(format!("auto-may-start-{}", other.id), &*other.input.name).small().icon(kind_icon(&other.input.kind));
                    button.pressed(input.may_start.contains(&other.id)).on_press(toggle).build(theme)
                })
                .collect();
            if !others.is_empty() {
                rows.push(Row::wide("may-start", fields.may_start, fields.may_start_hint).build(Self::presets("auto-may-start", fields.may_start, others), theme));
            }
        }
        if let Some(trigger) = self.trigger {
            let hint = if agentic(input) { fields.keys_hint } else { fields.keys_script_hint };
            rows.push(Row::wide("keys", fields.keys, hint).build(keys::panel(self, &trigger.id), theme));
        }
        rows
    }

    /// What its runs start without.
    fn restrict(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let lists = [
            (Text::Plugins, "plugins-off", fields.plugins_off, fields.plugins_off_hint, ALL_PLUGINS),
            (Text::Servers, "servers-off", fields.servers_off, fields.servers_off_hint, "github"),
            (Text::ClaudeMd, "claude-md-off", fields.claude_md_off, fields.claude_md_off_hint, "/path/to/CLAUDE.md"),
            (Text::Skills, "skills-off", fields.skills_off, fields.skills_off_hint, "deploy"),
            (Text::Tools, "tools-off", fields.tools_off, fields.tools_off_hint, "Workflow"),
        ];
        let mut rows: Vec<El> = lists
            .into_iter()
            .map(|(what, key, title, hint, placeholder)| {
                Row::wide(key, title, hint).build(self.field(what, title, |field| field.placeholder(placeholder).rows(3, 12).code()), self.theme)
            })
            .collect();
        let memory = self.switch("auto-memory-off", fields.memory_off, self.input.restrict.auto_memory_off, |input, off| input.restrict.auto_memory_off = off);
        rows.push(Row::new("memory-off", fields.memory_off, fields.memory_off_hint).build(memory, self.theme));
        rows
    }

    fn options(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input) = (self.theme, self.input);
        let bots = &self.app.state.teams.automations().messengers;
        let mut rows = Vec::new();
        if !bots.is_empty() {
            let buttons = bots.iter().map(|bot| {
                let id = bot.id.clone();
                let toggle = move |app: &mut Snowkite, tx: &mut Tx| edited(app, |input| toggled(&mut input.messengers, &id), tx);
                let button = Button::new(format!("auto-bot-{}", bot.id), &*bot.name).small().icon(chat_app(ChatApp::of(&bot.kind), sizes::ICON_SM));
                button.pressed(input.messengers.contains(&bot.id)).on_press(toggle).build(theme)
            });
            rows.push(Row::wide("messengers", fields.messengers, fields.messengers_hint).build(Self::presets("auto-bots", fields.messengers, buttons.collect()), theme));
            if !input.messengers.is_empty() && !only(input) {
                let done = self.switch("auto-notify-done", fields.notify_done, input.notify_done, |input, on| input.notify_done = on);
                rows.push(Row::new("notify-done", fields.notify_done, fields.notify_done_hint).build(done, theme));
            }
        }
        if !only(input) && provider_can(input.provider.as_deref(), Capability::Remote) {
            let remote = self.switch("auto-remote", fields.remote, input.remote, |input, on| input.remote = on);
            rows.push(Row::new("remote", fields.remote, fields.remote_hint).build(remote, theme));
        }
        rows
    }

    /// Its deletion, on a second press.
    fn danger(&self, id: &str) -> El {
        let c = &self.theme.colors;
        let words = &t().automata.triggers;
        let sure = self.ui.removing;
        let id = id.to_owned();
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            if sure {
                send(app, &ClientMessage::DeleteTrigger { id: id.clone() }, tx);
            } else {
                kept(app).removing = true;
            }
        };
        let button = Button::new("auto-remove", if sure { words.confirm_remove } else { words.remove }).icon(icons::remove()).tone(Tone::Danger).on_press(press);
        let button = button.build(self.theme).on_focus_lost(|app: &mut Snowkite, _: &mut Tx| kept(app).removing = false);
        let said = text(words.remove_text).font(sizes::SMALL).color(c.text_muted).wrap().grow(1.0).min_w(0.0);
        row().key("auto-danger").w_full().mt(12.0).pt(12.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2).child(said).child(button)
    }

    /// What it will do, as the board will show it.
    fn preview(&self) -> El {
        let c = &self.theme.colors;
        let (input, clock) = (self.input, &self.clock);
        let words = &t().automata.board;
        let (editor, detail) = (&words.editor, &words.detail);
        let nexts = clock.nexts(input, 3);
        let name = Some(input.name.trim()).filter(|name| !name.is_empty()).unwrap_or(editor.untitled);
        let small = |words: String| text(words).font(sizes::SMALL).color(c.text_muted).truncate();
        let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
        let icon = if input.team.is_empty() { kind_icon(&input.kind) } else { icons::pipeline() };
        let mut line = row().key("auto-preview-row").w_full().pl(8.0).pr(10.0).py(8.0).gap(10.0).items_center().radius(sizes::RADIUS_MD).fill(c.node).box_shadow(edge);
        let said = col().grow(1.0).min_w(0.0).gap(1.0).child(text(name.to_owned()).font(MEDIUM).color(c.text).truncate()).child(small(clock.schedule(input)));
        line = line.child(tile(icon, self.theme)).child(said);
        if let Some(&first) = nexts.first() {
            line = line.child(col().gap(1.0).items_end().child(digits(text(clock.time(first)).font(MEDIUM).color(c.text))).child(small(clock.day(first))));
        }

        let caps = [(input.max_minutes > 0).then(|| format!("{} min", input.max_minutes)), (input.max_cost > 0.0).then(|| format!("{} $", input.max_cost))];
        let caps = caps.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let starts = if only(input) {
            detail.a_script.to_owned()
        } else if input.team.is_empty() {
            (detail.session)(&self.runs_on())
        } else {
            self.team().unwrap_or(t().automata.triggers.errors.team).to_owned()
        };
        let mut facts = vec![(detail.launches, starts, false)];
        if input.team.is_empty() {
            let folder = folder_words(&input.cwd);
            facts.push((detail.folder, if folder.is_empty() { "-".to_owned() } else { folder }, true));
        }
        if agentic(input) {
            facts.push((detail.mode, mode_label(input.permission_mode.clone(), true).to_owned(), false));
        }
        let cap = match input.script.as_ref().filter(|script| script.only) {
            Some(script) => format!("{} min", script.script.minutes),
            None if caps.is_empty() => detail.no_cap.to_owned(),
            None => caps,
        };
        facts.push((detail.cap, cap, false));
        let facts = facts.into_iter().map(|(name, said, code)| {
            let font = if code { sizes::SMALL.mono() } else { sizes::SMALL };
            let said = text(said.clone()).font(font).color(c.text).truncate().shrink().help_when_truncated(said);
            row().w_full().min_h(32.0).gap(16.0).items_center().justify_between().child(text(name).font(sizes::SMALL).color(c.text_muted)).child(said)
        });

        let mut body = col().key("auto-preview").w_full().h_full().px(16.0).pt(14.0).pb(16.0).gap(8.0).role("complementary").label(editor.preview).scroll(ScrollSpec::default());
        body = body.child(heading(editor.preview, self.theme)).child(line).child(heading(editor.what, self.theme).mt(10.0));
        body = body.child(col().w_full().children(lined(facts.collect(), self.theme)));
        if !nexts.is_empty() {
            let list = nexts.iter().map(|&at| {
                let ring = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.text_muted, inset: true };
                let said = digits(text(format!("{}, {}", capitalized(&clock.short_weekday(at)), clock.time(at))).font(sizes::SMALL).color(c.text_secondary));
                row().role("listitem").gap(8.0).items_center().child(el().size(5.0, 5.0).radius(2.5).box_shadow(ring)).child(said)
            });
            body = body.child(heading(editor.nexts, self.theme).mt(10.0)).child(col().w_full().gap(6.0).role("list").label(editor.nexts).children(list.collect::<Vec<_>>()));
        }
        if input.kind == TriggerKind::Webhook {
            body = body.child(text(t().automata.triggers.by_hook).font(sizes::SMALL).color(c.text_faint).wrap().w_full());
        }
        card(self.app, "editor-preview", c.canvas).w(304.0).h_full().child(body)
    }
}

fn own_folder(app: &mut Snowkite) -> &mut TextEdit {
    &mut kept(app).folder
}

fn script_folder(app: &mut Snowkite) -> &mut TextEdit {
    &mut kept(app).script_folder
}

/// On when it was off, and the other way round.
fn toggled(ids: &mut Vec<String>, id: &str) {
    if ids.iter().any(|each| each == id) {
        ids.retain(|each| each != id);
    } else {
        ids.push(id.to_owned());
    }
}

/// Its runs work on another agent: what only the one before took goes.
fn on_provider(input: &mut TriggerInput, provider: Option<String>) {
    input.model = String::new();
    if provider.is_some() {
        (input.effort, input.remote, input.browser, input.account, input.restrict) = (Effort::default(), false, AccountsBrowser::default(), String::new(), no_restrict());
    }
    input.provider = provider;
}

/// How an automation names an account: the one of this computer has no id of its own.
fn stored(account: &AccountInfo) -> &str {
    if account.id.is_empty() { "main" } else { &account.id }
}

fn account_name(account: &AccountInfo) -> &str {
    if account.name.is_empty() { t().common.accounts.main } else { &account.name }
}
