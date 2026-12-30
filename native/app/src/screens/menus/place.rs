//! Where a new session works: on the user's files, or in a copy apart, and what that copy starts from.

use std::rc::Rc;

use rune::{Align, Cursor, Cx, El, Key, KeyEvent, Side, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::capitalized;
use snowkite_core::state::list::starts::StartFrom;
use snowkite_core::words::t;

use super::Open;
use super::tune::{outside, surface};
use crate::kit::over::over;
use crate::kit::{Button, Tone};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What the button and its menu read each time they are drawn.
#[derive(Clone, Debug, Default)]
pub struct PlaceProps {
    pub isolated: bool,
    /// the one the folder is on
    pub branch: String,
    pub from: Option<StartFrom>,
    pub base: String,
    pub dirty: u64,
    /// who already works in the folder, in a sentence
    pub busy: Option<String>,
}

type Props = Rc<dyn Fn(&Snowkite) -> Option<PlaceProps>>;
type Isolates = Rc<dyn Fn(&mut Snowkite, bool, &mut Tx)>;
type Starts = Rc<dyn Fn(&mut Snowkite, &mut Tx)>;

#[derive(Clone)]
pub(super) struct OpenPlace {
    key: String,
    window: Option<String>,
    props: Props,
    isolates: Isolates,
    starts: Starts,
}

struct Start {
    lead: &'static str,
    name: String,
    whole: String,
    icon: El,
}

impl PlaceProps {
    fn start(&self) -> Start {
        let leads = &t().branches.launcher.leads;
        match &self.from {
            Some(StartFrom::Worktree { branch, .. }) => Start { lead: leads.copy, name: branch.clone(), whole: branch.clone(), icon: icons::folder() },
            Some(StartFrom::Pull { number, title }) => Start { lead: leads.pull, name: format!("#{number}"), whole: format!("#{number} {title}"), icon: icons::pull_request() },
            _ => Start { lead: leads.branch, name: self.base.clone(), whole: self.base.clone(), icon: icons::branch() },
        }
    }

    /// What is under the start, and whether it warns.
    fn start_hint(&self) -> (String, bool) {
        let words = &t().branches.launcher;
        match &self.from {
            Some(StartFrom::Worktree { .. }) => (words.already.to_owned(), false),
            _ if self.dirty > 0 => ((words.dirty)(self.dirty as f64), true),
            Some(StartFrom::Pull { title, .. }) => (title.clone(), false),
            _ => (words.other_start.to_owned(), false),
        }
    }

    fn said(&self) -> String {
        let words = &t().branches.launcher;
        let start = self.start();
        let said = if self.isolated { format!("{} {}. {}.", capitalized(start.lead), start.whole, words.copy_hint) } else { format!("{} {}.", words.here_hint, self.branch) };
        self.busy.iter().cloned().chain([said]).collect::<Vec<_>>().join(" ")
    }
}

/// The button that says where the session will work, keyed `<key>-trigger`. `starts` opens the list of what a copy can
/// start from, under the same key.
pub fn place_menu(
    app: &Snowkite,
    key: &str,
    props: impl Fn(&Snowkite) -> Option<PlaceProps> + 'static,
    isolates: impl Fn(&mut Snowkite, bool, &mut Tx) + 'static,
    starts: impl Fn(&mut Snowkite, &mut Tx) + 'static,
) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.launcher;
    let shown = props(app)?;
    let start = shown.start();
    let chevron = icons::sized(icons::chevron_down(), sizes::ICON_SM);
    let (name, label, icon, after) = if shown.isolated {
        let from = format!("{} {}", start.lead, start.name);
        let label = format!("{} {from}", words.copied);
        let from = text(from).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0).max_w(224.0);
        (words.copied, label, icons::copy(), row().shrink().min_w(0.0).gap(6.0).items_center().child(from).child(chevron))
    } else {
        (words.here, words.here.to_owned(), icons::pencil(), chevron)
    };
    let (props, isolates, starts): (Props, Isolates, Starts) = (Rc::new(props), Rc::new(isolates), Rc::new(starts));
    let opened = key.to_owned();
    let press = move |app: &mut Snowkite, tx: &mut Tx| {
        if is_open(app, &opened) {
            app.menus.open = None;
            return;
        }
        let place = OpenPlace { key: opened.clone(), window: tx.window_key().map(str::to_owned), props: props.clone(), isolates: isolates.clone(), starts: starts.clone() };
        let first = if props(app).is_some_and(|shown| shown.isolated) { "copy" } else { "here" };
        show(app, place, first, tx);
    };
    let button = Button::new(format!("{key}-trigger"), name).icon(icon).after(after).tone(Tone::Quiet).help(shown.said()).on_press(press);
    Some(button.build(theme).label(label).expanded(is_open(app, key)))
}

fn is_open(app: &Snowkite, key: &str) -> bool {
    match &app.menus.open {
        Some(Open::Place(open)) => open.key == key,
        Some(Open::Picker(open)) => open.key == key && open.state.is_open(),
        _ => false,
    }
}

fn show(app: &mut Snowkite, place: OpenPlace, row: &str, tx: &mut Tx) {
    let keys = tx.by_keys();
    tx.focus_when_shown(format!("{}-{row}", place.key), keys);
    app.menus.open = Some(Open::Place(Box::new(place)));
}

/// From the list of starts to the menu it was opened from; false when it was not opened from one.
pub(super) fn back(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let Some(Open::Picker(open)) = &mut app.menus.open else { return false };
    let Some(place) = open.from.take() else { return false };
    show(app, *place, "start", tx);
    true
}

pub(super) fn leave(app: &mut Snowkite, _: &mut Tx) {
    app.menus.open = None;
}

/// Once a frame: closes when there is no longer a choice to make.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let Some(Open::Place(open)) = &app.menus.open else { return false };
    let gone = open.window.as_deref() == tx.window_key() && (open.props)(app).is_none();
    if gone {
        app.menus.open = None;
    }
    gone
}

fn opened(app: &Snowkite) -> Option<OpenPlace> {
    match &app.menus.open {
        Some(Open::Place(open)) => Some((**open).clone()),
        _ => None,
    }
}

fn isolate(app: &mut Snowkite, isolated: bool, tx: &mut Tx) {
    if let Some(open) = opened(app) {
        (open.isolates)(app, isolated, tx);
    }
}

fn open_starts(app: &mut Snowkite, tx: &mut Tx) {
    let Some(place) = opened(app) else { return };
    (place.starts)(app, tx);
    if let Some(Open::Picker(open)) = &mut app.menus.open {
        open.from = Some(Box::new(place));
    }
}

fn move_focus(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = opened(app) else { return false };
    let isolated = (open.props)(app).is_some_and(|shown| shown.isolated);
    let rows = if isolated { &["here", "copy", "start"][..] } else { &["here", "copy"][..] };
    let at = tx.focused().and_then(|focused| rows.iter().position(|row| focused == format!("{}-{row}", open.key)));
    let last = rows.len() - 1;
    let next = match (event.key.clone(), at) {
        (Key::Down, Some(at)) => (at + 1) % rows.len(),
        (Key::Up, Some(at)) => at.checked_sub(1).unwrap_or(last),
        (Key::Down | Key::Home, _) => 0,
        (Key::Up | Key::End, _) => last,
        (Key::Right, Some(2)) => {
            open_starts(app, tx);
            return true;
        }
        (Key::Tab, _) => {
            app.menus.open = None;
            tx.return_focus(format!("{}-trigger", open.key), true);
            return true;
        }
        _ => return false,
    };
    tx.focus(format!("{}-{}", open.key, rows[next]), true);
    true
}

struct Row {
    icon: El,
    title: String,
    hint: String,
    warns: bool,
    lit: bool,
    mark: Option<El>,
}

impl Row {
    fn draw(self, key: String, theme: &Theme) -> El {
        let c = &theme.colors;
        let ink = if self.lit { c.text } else { c.text_muted };
        let square = el().size(32.0, 32.0).center().radius(sizes::RADIUS_MD).fill(c.tint_1).border(sizes::BORDER, c.tint_3).child(icons::sized(self.icon, 15.0).color(ink));
        let title = text(self.title).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text).truncate().a11y_hidden();
        let hint = text(self.hint).font(sizes::SMALL).color(if self.warns { c.permission } else { c.text_muted }).truncate().a11y_hidden();
        let said = col().grow(1.0).shrink().min_w(0.0).child(title).child(hint);
        let mark = row().w(16.0).justify_center().children(self.mark.map(|mark| icons::sized(mark, sizes::ICON_SM).color(ink)));
        let body = row().w_full().h(52.0).pl(8.0).pr(10.0).gap(11.0).items_center().radius(sizes::RADIUS_MD).hover_fill(c.tint_2).cursor(Cursor::Pointer);
        body.focus_ring(2.0, -2.0, c.focus).child(square).child(said).child(mark).key(key)
    }
}

pub(super) fn overlay(app: &Snowkite, open: &OpenPlace, cx: &mut Cx<Snowkite>) -> Option<El> {
    if open.window.as_deref() != cx.window_key() {
        return None;
    }
    let shown = (open.props)(app)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.launcher;
    let choice = |name: &str, copy: bool, icon: El, title: &str, hint: String| {
        let on = shown.isolated == copy;
        let label = format!("{title}, {hint}");
        let body = Row { icon, title: title.to_owned(), hint, warns: false, lit: on, mark: on.then(icons::check) }.draw(format!("{}-{name}", open.key), theme);
        let press = move |app: &mut Snowkite, tx: &mut Tx| isolate(app, copy, tx);
        headless::Button::new(body).label(label).on_press(press).build().role("menuitemradio").checked(on)
    };
    let mut panel = surface(theme).w(304.0_f32.min(cx.window_width() - 16.0)).padding(5.0);
    panel = panel.child(choice("here", false, icons::pencil(), words.here, format!("{} {}", words.here_hint, shown.branch)));
    panel = panel.child(choice("copy", true, icons::copy(), words.copy, words.copy_hint.to_owned()));
    if shown.isolated {
        let start = shown.start();
        let (hint, warns) = shown.start_hint();
        let title = format!("{} {}", capitalized(start.lead), start.name);
        let label = format!("{} {}, {hint}", capitalized(start.lead), start.whole);
        let body = Row { icon: start.icon, title, hint, warns, lit: false, mark: Some(icons::chevron_right()) }.draw(format!("{}-start", open.key), theme).help(start.whole);
        let line = el().w_full().py(5.0).child(el().w_full().h(1.0).fill(c.tint_2));
        panel = panel.child(line).child(headless::Button::new(body).label(label).on_press(open_starts).build().role("menuitem"));
    }
    let trigger = format!("{}-trigger", open.key);
    let close = |app: &mut Snowkite, tx: &mut Tx| {
        if let Some(open) = opened(app) {
            app.menus.open = None;
            tx.return_focus(format!("{}-trigger", open.key), true);
        }
    };
    let panel = panel.anchored_fit(trigger.clone(), Side::Bottom, Align::Start, 6.0).anchored_round().child(outside(&open.key, leave));
    let panel = panel.key(format!("{}-panel", open.key)).role("menu").label(words.place).focus_return(trigger).chain_on_key(move_focus).chain_on_escape(close);
    Some(over(el(), [panel.transition(Transition::opacity())]).absolute(0.0, 0.0).w_full().h_full())
}
