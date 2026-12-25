//! The small pieces the steps of the panel are made of (`src/command/GitParts.tsx`, `LineCounts.tsx`), for the code of a
//! change and the pull requests too. `key` tells each from the others of the session's window.

use std::rc::Rc;

use atrium_core::help::format::{Locale, short_count, split_path};
use atrium_core::protocol::{GitFile, GitFileStatus, GitOutcome};
use atrium_core::state::desk::ToastKind;
use atrium_core::state::git::places::Tone;
use atrium_core::words::{locale, t};
use rune::{Color, Cursor, El, IntoPressHandler, LiveRegion, ScrollSpec, TextStyle, Tx, TxHandler, col, el, row, text};
use rune_kit::Placement;
use rune_kit::headless;

use crate::kit::shown::kbd;
use crate::kit::{Button, Tone as Kind, digits, icon_button};
use crate::screens::menus::{Action, Item, MenuItems, menu_under};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// Says why an action failed; true when it did not.
pub fn toast_failure(app: &mut Atrium, outcome: &GitOutcome, tx: &mut Tx) -> bool {
    if !outcome.ok {
        let why = outcome.why.clone().unwrap_or_default();
        app.act(tx, |desk| desk.toast(ToastKind::Error, &why));
    }
    outcome.ok
}

/// The end of an action of which only the failure is news.
pub fn say_failure(app: &mut Atrium, outcome: GitOutcome, tx: &mut Tx) {
    toast_failure(app, &outcome, tx);
}

/// The colour of a tone, that of quiet words when idle.
pub fn tone_color(tone: Tone, theme: &Theme) -> Color {
    let c = &theme.colors;
    match tone {
        Tone::Bad => c.error,
        Tone::Warn => c.permission,
        Tone::Good => c.reply,
        Tone::Work => c.working,
        Tone::Done => c.accent,
        Tone::Idle => c.text_muted,
    }
}

/// The point before a name.
pub fn dot(tone: Tone, theme: &Theme) -> El {
    el().size(6.0, 6.0).radius(3.0).fill(tone_color(tone, theme)).a11y_hidden()
}

pub fn quiet(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(sizes::SMALL).color(theme.colors.text_muted)
}

/// A line that says there is nothing, or that something is being read.
pub fn note(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full().py(sizes::SPACE_3)
}

/// "+12 −3", in two colours; `short`: "+11k −2k".
pub fn line_counts(added: u64, removed: u64, short: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let shown = |count: u64| if short { short_count(if locale() == "fr" { Locale::Fr } else { Locale::En }, count) } else { count.to_string() };
    let part = |words: String, ink: Color| digits(text(words).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).mono()).color(ink).a11y_hidden());
    row()
        .gap(6.0)
        .items_center()
        .role("img")
        .label((t().session.changes.line_counts)(added as f64, removed as f64))
        .children((added > 0 || removed == 0).then(|| part(format!("+{}", shown(added)), c.reply)))
        .children((removed > 0 || short).then(|| part(format!("−{}", shown(removed)), c.error)))
}

/// The lines a file gained and lost, or what happened to it when there are none to count.
pub fn file_counts(file: &GitFile, theme: &Theme) -> El {
    if file.status != GitFileStatus::Conflict && !file.binary && file.added + file.removed > 0 {
        return line_counts(file.added, file.removed, false, theme);
    }
    let words = t().git.work.status.get(file.status.as_str()).unwrap_or_default();
    let words = quiet(words, theme);
    if file.status == GitFileStatus::Conflict { words.color(theme.colors.error) } else { words }
}

/// A path, its folder cut first.
pub fn file_path(path: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let (folder, name) = split_path(path);
    let font = sizes::SMALL.mono();
    let folder = (!folder.is_empty()).then(|| text(folder.to_owned()).font(font).color(c.text_muted).truncate().shrink().min_w(0.0));
    row().min_w(0.0).shrink().help(path.to_owned()).children(folder).child(text(name.to_owned()).font(font).color(c.text))
}

/// A box to tick.
pub fn tick(key: String, on: bool, label: String, disabled: bool, theme: &Theme, change: impl Fn(&mut Atrium, bool, &mut Tx) + 'static) -> El {
    let c = &theme.colors;
    let edge = if on { c.accent } else { c.line };
    let mut body = row().key(key).size(16.0, 16.0).items_center().justify_center().radius(5.0).border(1.5, edge).focus_ring(2.0, 2.0, c.focus);
    if on {
        body = body.fill(c.accent).child(icons::sized(icons::check(), 11.0).color(c.accent_text));
    }
    body = if disabled { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
    headless::Checkbox::new(on, body).label(label).disabled(disabled).on_toggle_tx(move |app: &mut Atrium, tx: &mut Tx| change(app, !on, tx)).build()
}

/// A title that opens what is under it. `opened`: until the user says otherwise.
pub fn fold(app: &Atrium, key: &str, title: &str, note: Option<String>, opened: bool, content: impl FnOnce() -> El) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let open = is_open(app, key, opened);
    let chevron = icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_SM).color(c.text_muted).group_color(c.text);
    let head = row().key(key.to_owned()).w_full().min_h(40.0).gap(sizes::SPACE_2).items_center().border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    let head = head.hover_group().cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(chevron).child(text(title.to_owned()).font(sizes::STRONG).color(c.text));
    let said = note.as_ref().map_or(title.to_owned(), |note| format!("{title}, {note}"));
    let head = headless::Button::new(head.children(note.map(|note| quiet(note, theme)))).label(said).expanded(open).on_press(toggle(key, open)).build();
    col().w_full().mt(sizes::SPACE_2).role("region").label(title.to_owned()).child(head).children(open.then(content))
}

/// Whether what is kept under `key` is open. `opened`: until the user says otherwise.
pub(super) fn is_open(app: &Atrium, key: &str, opened: bool) -> bool {
    app.git_panel.unfolded.get(key).copied().unwrap_or(opened)
}

/// Closes what is kept under `key` when it is `open`, opens it otherwise.
pub(super) fn toggle(key: &str, open: bool) -> impl Fn(&mut Atrium, &mut Tx) + 'static {
    let key = key.to_owned();
    move |app: &mut Atrium, _: &mut Tx| {
        app.git_panel.unfolded.insert(key.clone(), !open);
    }
}

/// A title over a part of the panel, with a quiet note after it.
pub fn section(title: &str, note: Option<String>, content: El, theme: &Theme) -> El {
    let c = &theme.colors;
    let head = row().w_full().min_h(32.0).pb(sizes::SPACE_1).gap(sizes::SPACE_2).items_center().border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    let head = head.child(text(title.to_owned()).font(sizes::STRONG).color(c.text).role("heading")).children(note.map(|note| quiet(note, theme)));
    col().w_full().mt(sizes::SPACE_5).role("region").label(title.to_owned()).child(head).child(content)
}

/// An icon, a name, how it stands, and what can be done about it.
pub struct StateRow {
    icon: El,
    title: String,
    note: Option<String>,
    tone: Option<Tone>,
    end: Option<El>,
    /// its key, whether it is open from the start, and what it holds
    inside: Option<(String, bool, El)>,
}

impl StateRow {
    pub fn new(icon: El, title: impl Into<String>) -> Self {
        Self { icon, title: title.into(), note: None, tone: None, end: None, inside: None }
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// The colour of its icon.
    pub fn tone(mut self, tone: Option<Tone>) -> Self {
        self.tone = tone;
        self
    }

    pub fn end(mut self, end: El) -> Self {
        self.end = Some(end);
        self
    }

    /// A press on it opens this. `opened`: until the user says otherwise.
    pub fn inside(mut self, key: impl Into<String>, opened: bool, inside: El) -> Self {
        self.inside = Some((key.into(), opened, inside));
        self
    }

    pub fn build(self, app: &Atrium) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let icon = icons::sized(self.icon, sizes::ICON_SM).color(tone_color(self.tone.unwrap_or(Tone::Idle), theme));
        let name = text(self.title.clone()).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).help_when_truncated(self.title.clone());
        let said = self.note.as_ref().map_or(self.title.clone(), |note| format!("{}, {note}", self.title));
        let line = row().grow(1.0).min_w(0.0).min_h(32.0).gap(10.0).items_center().child(icon).child(name).children(self.note.map(|note| quiet(note, theme)));
        let (line, inside) = match self.inside {
            None => (line, None),
            Some((key, opened, inside)) => {
                let open = is_open(app, &key, opened);
                let look = line.key(format!("git-row-{key}")).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus);
                let head = headless::Button::new(look).label(said).expanded(open).on_press(toggle(&key, open)).build();
                (head, open.then(|| col().w_full().pl(24.0).child(inside)))
            }
        };
        let head = row().w_full().gap(sizes::SPACE_2).items_center().child(line).children(self.end);
        col().w_full().role("region").label(self.title).child(head).children(inside)
    }
}

/// One of a menu.
pub struct Choice {
    pub label: String,
    pub text: Option<String>,
    pub icon: Option<El>,
    /// one of several: whether it is the one
    pub checked: Option<bool>,
    pub run: Action,
}

impl Choice {
    pub fn new(label: impl Into<String>, run: impl Fn(&mut Atrium, &mut Tx) + 'static) -> Self {
        Self { label: label.into(), text: None, icon: None, checked: None, run: Rc::new(run) }
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into()).filter(|text: &String| !text.is_empty());
        self
    }

    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
}

/// `button` opens these: they are worked out again while the menu is open, and none closes it. The button is keyed
/// `<key>-trigger`.
pub fn choice_menu(key: String, label: &'static str, button: El, up: bool, choices: impl Fn(&Atrium) -> Vec<Choice> + 'static) -> El {
    menu_under(key, button, move |app| {
        let placed = if up { Placement::TopEnd } else { Placement::BottomStart };
        choices(app).into_iter().fold(MenuItems::new(label).min_width(208.0).max_width(352.0).placement(placed), |menu, choice| {
            let mut item = Item::new(choice.label);
            if let Some(text) = choice.text {
                item = item.description(text);
            }
            if let Some(icon) = choice.icon {
                item = item.icon(icon);
            }
            if let Some(checked) = choice.checked {
                item = item.radio(checked);
            }
            let run = choice.run;
            menu.item(item.on_select(move |app, tx| run(app, tx)))
        })
    })
}

type Choices = Rc<dyn Fn(&Atrium) -> Vec<Choice>>;

/// The one main action of what is shown: Cmd+Enter does it from anywhere in the panel.
pub struct MainAction {
    label: String,
    note: Option<String>,
    /// beside the note
    end: Option<El>,
    disabled: bool,
    busy: bool,
    /// under the chevron beside it, with what tells its menu from the others
    choices: Option<(String, Choices)>,
    /// what is done instead, on its left
    left: Option<(String, TxHandler)>,
    press: TxHandler,
}

impl MainAction {
    pub fn new<M>(label: impl Into<String>, press: impl IntoPressHandler<M>) -> Self {
        Self { label: label.into(), note: None, end: None, disabled: false, busy: false, choices: None, left: None, press: press.into_tx_handler() }
    }

    /// Over the button.
    pub fn note(mut self, note: Option<String>) -> Self {
        self.note = note;
        self
    }

    /// Beside the note: what takes back what the button would do.
    pub fn end(mut self, end: El) -> Self {
        self.end = Some(end);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn choices(mut self, session: &str, choices: impl Fn(&Atrium) -> Vec<Choice> + 'static) -> Self {
        self.choices = Some((format!("git-more-{session}"), Rc::new(choices)));
        self
    }

    pub fn left<M>(mut self, label: impl Into<String>, press: impl IntoPressHandler<M>) -> Self {
        self.left = Some((label.into(), press.into_tx_handler()));
        self
    }

    pub fn build(self, app: &Atrium) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let idle = !self.disabled && !self.busy;
        if idle {
            app.git_panel.main.borrow_mut().get_or_insert(self.press.clone());
        }
        let split = self.choices.is_some();
        let near = if split { 2.0 } else { sizes::RADIUS_MD };
        let (fill, ink) = if self.disabled { (c.tint_2, c.text_muted) } else { (c.accent, c.accent_text) };
        let words = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM);
        let mut body = row().key("git-main").grow(1.0).min_w(0.0).h(sizes::HEIGHT_LARGE).px(10.0).gap(6.0).items_center().justify_center();
        body = body.corners([sizes::RADIUS_MD, near, near, sizes::RADIUS_MD]).fill(fill).focus_ring(2.0, 2.0, c.focus).busy(self.busy);
        if idle {
            body = body.hover_fill(c.accent.mix(c.accent_text, 0.12)).cursor(Cursor::Pointer).press_offset(0.0, 1.0);
        }
        body = body.children(self.busy.then(|| icons::sized(icons::starting(), sizes::ICON_SM).color(ink)));
        body = body.child(text(self.label.clone()).key("words").font(words).color(ink).truncate().shrink().a11y_hidden());
        body = body.help_when_descendant_truncated("words", self.label.clone(), None);
        if idle {
            let keys = if cfg!(target_os = "macos") { "⌘↵" } else { "Ctrl↵" };
            body = body.child(kbd(keys, true, theme).a11y_hidden());
        }
        let press = self.press;
        let main = headless::Button::new(body).label(self.label).disabled(self.disabled).aria_disabled(self.busy).on_press(press).build();
        let more = self.choices.map(|(key, choices)| {
            let words = t().git.more;
            let look = row().size(sizes::HEIGHT_LARGE, sizes::HEIGHT_LARGE).items_center().justify_center().corners([near, sizes::RADIUS_MD, sizes::RADIUS_MD, near]);
            let look = look.fill(c.accent).hover_fill(c.accent.mix(c.accent_text, 0.12)).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).help(words);
            let look = look.child(icons::sized(icons::chevron_up(), sizes::ICON_SM).color(c.accent_text));
            choice_menu(key, words, headless::Button::new(look).label(words).build(), true, move |app| choices(app))
        });
        let go = row().w_full().gap(1.0).child(main).children(more);
        let noted = (self.note.is_some() || self.end.is_some()).then(|| {
            let note = quiet(self.note.unwrap_or_default(), theme).wrap().grow(1.0).min_w(0.0);
            row().w_full().min_h(20.0).gap(sizes::SPACE_2).items_center().child(note).children(self.end)
        });
        let go = col().gap(sizes::SPACE_2).children(noted).child(go);
        match self.left {
            None => go.w_full(),
            Some((label, press)) => {
                let left = Button::new("git-left", label).tone(Kind::Quiet).disabled(self.busy).on_press(press).build(theme).h(sizes::HEIGHT_LARGE);
                row().w_full().gap(sizes::SPACE_2).items_end().child(left).child(go.grow(1.0).min_w(0.0))
            }
        }
    }
}

/// What the main action's part of a step is drawn in: the foot of the panel, always in sight. Drawn with the step, it
/// shows only while the step is open and nobody drives.
pub fn foot(app: &Atrium, children: impl IntoIterator<Item = El>) {
    app.git_panel.foot.borrow_mut().extend(children);
}

/// Done at its second press only, within four seconds and as long as it has the keyboard. `icon`: shown until the first,
/// in the place of its name.
pub fn confirm_button(app: &Atrium, key: String, label: &str, confirm: &str, icon: Option<El>, act: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
    let theme = &app.look.theme;
    let asked = app.git_panel.sure.as_ref().is_some_and(|sure| sure.key == key);
    let button = match icon {
        _ if asked => Button::new(key.clone(), confirm).tone(Kind::Danger).small(),
        Some(icon) => icon_button(key.clone(), label, icon).small(),
        None => Button::new(key.clone(), label).tone(Kind::Quiet).small(),
    };
    let left = key.clone();
    let press = move |app: &mut Atrium, tx: &mut Tx| {
        if app.git_panel.sure.take().is_some_and(|sure| sure.key == key) {
            act(app, tx);
        } else {
            app.git_panel.sure = Some(super::Sure { key: key.clone(), until: None });
        }
    };
    button.on_press(press).build(theme).on_focus_change(move |app: &mut Atrium, on: bool, _: &mut Tx| {
        if !on && app.git_panel.sure.as_ref().is_some_and(|sure| sure.key == left) {
            app.git_panel.sure = None;
        }
    })
}

/// Something went wrong, or needs a look: a title, words, the lines a command wrote, and what can be done.
pub fn notice(tone: Tone, title: &str, words: Option<String>, log: Option<String>, end: Vec<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let mut all = col().w_full().padding(sizes::SPACE_3).gap(4.0).radius(sizes::RADIUS_MD).fill(tone_color(tone, theme).alpha(0.09)).role("status").live_region(LiveRegion::Polite);
    all = all.child(text(title.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text).wrap().w_full());
    all = all.children(words.map(|words| text(words).font(sizes::SMALL).color(c.text_secondary).wrap().wrap_anywhere().selectable(true).w_full()));
    all = all.children(log.map(|log| {
        let log = text(log)
            .font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).lh(sizes::TEXT_2XS * 1.6).mono())
            .color(c.text_secondary)
            .wrap()
            .wrap_anywhere()
            .selectable(true)
            .w_full();
        col().w_full().max_h(144.0).padding(sizes::SPACE_2).radius(sizes::RADIUS_SM).fill(c.canvas).scroll(ScrollSpec::default()).child(log)
    }));
    all.children((!end.is_empty()).then(|| row().w_full().flex_wrap().gaps(6.0, 6.0).pt(6.0).children(end)))
}

/// Who, by the first letter of their name.
pub fn face(login: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let first = login.chars().next().map(|letter| letter.to_uppercase().collect::<String>()).unwrap_or_default();
    let first = text(first).font(TextStyle::new(9.0, sizes::SEMIBOLD)).color(c.text_secondary);
    row().size(16.0, 16.0).items_center().justify_center().radius(8.0).fill(c.tint_3).child(first).a11y_hidden()
}
