//! At the top of the window, whatever session is open, while one has the mouse, is paused or asks: Stop is always a click
//! away. `src/command/ComputerBar.tsx`.

use atrium_core::protocol::{ComputerCommand, ComputerPhase};
use atrium_core::state::desk::{PanelView, View};
use atrium_core::state::workspace::computer::{ToComputer, bar_session, go_to_computer};
use atrium_core::words::t;
use rune::{Cursor, Cx, El, LiveRegion, Tx, col, el, row, text};
use rune_kit::headless;

use super::{command, large_stop, name_of, on_device, phase_name, session_of, state_of, stop};
use crate::kit::{Button, Tone, ring};
use crate::theme::sizes;
use crate::{Atrium, icons};

/// One column under this width (40rem): a thumb must not miss Stop.
const NARROW: f32 = 640.0;

struct Desk<'a>(&'a mut Atrium, &'a mut Tx);

impl ToComputer for Desk<'_> {
    fn close_settings(&mut self) {
        self.0.act(self.1, |desk| desk.open_settings(false, None, None));
    }
    fn close_launcher(&mut self) {
        self.0.act(self.1, |desk| desk.close_launcher());
    }
    fn show_sessions(&mut self) {
        self.0.act(self.1, |desk| desk.set_view(View::Focus));
    }
    fn show(&mut self, session: &str) {
        self.0.act(self.1, |desk| desk.show(session));
    }
    fn selected(&self) -> Option<&str> {
        self.0.state.desk.focused()
    }
    fn open_computer_panel(&mut self) {
        self.0.act(self.1, |desk| desk.show_panel(PanelView::Computer));
    }
}

pub(super) fn bar(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let id = bar_session(app.state.workspace.computers.all())?;
    let (session, state) = (session_of(app, id)?, state_of(app, id)?);
    let (theme, words) = (&app.look.theme, &t().computer);
    let c = &theme.colors;
    let name = name_of(session);
    let used = state.card.as_ref().map(|card| &card.app).or(state.app.as_ref()).map_or(words.no_app, |app| &app.name);
    let word = phase_name(state);
    let to = id.to_owned();
    let said = row()
        .key("computer-bar-session")
        .grow(1.0)
        .min_w(0.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_SM)
        .cursor(Cursor::Pointer)
        .help((words.open_tab)(name))
        .child(icons::sized(icons::mac_apps(), sizes::ICON_MD).color(c.text))
        .child(text(name.to_owned()).font(sizes::STRONG).color(c.text).truncate().min_w(0.0).shrink())
        .child(text(used.to_owned()).font(sizes::BODY).color(c.text).truncate().min_w(0.0).shrink())
        .child(text(word).font(sizes::SMALL).color(c.text_muted).truncate().min_w(0.0).shrink());
    let said = headless::Button::new(ring(said, theme))
        .label(format!("{name}, {used}, {word}"))
        .description((words.open_tab)(name))
        .on_press(move |app: &mut Atrium, tx: &mut Tx| go_to_computer(&to, &mut Desk(app, tx)))
        .build();
    let resume = (state.phase == ComputerPhase::Paused && !on_device(app))
        .then(|| command("computer-bar", id, ComputerCommand::Resume, words.resume).tone(Tone::Primary).small().build(theme));
    let stop = if cx.window_width() < NARROW {
        large_stop("computer-bar-stop", id, 40.0, theme)
    } else {
        Button::new("computer-bar-stop", words.stop).tone(Tone::Danger).small().icon(icons::square_stop()).on_press(stop(id)).build(theme)
    };
    // over a dialog too, which keeps the keyboard and stays open. Stop alone: a message at the top still shows over the rest
    let stop = row().raise().modal_exempt(true).radius(sizes::RADIUS_MD).fill(c.work).child(stop.preserve_focus_on_press(true));
    let bar = row()
        .key("computer-bar")
        .role("region")
        .label(words.tab)
        .w_full()
        .px(sizes::SPACE_3)
        .py(sizes::SPACE_2)
        .gap(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_LG)
        .fill(c.work)
        .border(sizes::BORDER, c.border)
        .child(said)
        // a button is read as a whole: its state is said here as it changes
        .child(el().absolute(0.0, 0.0).size(1.0, 1.0).role("status").label(word).live_region(LiveRegion::Polite))
        .children(resume)
        .child(stop);
    Some(col().w_full().px(sizes::GAP).pt(sizes::GAP).child(bar))
}
