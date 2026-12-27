//! At the top of the window, whatever session is open, while one has the mouse, is paused or asks, unless its Mac apps show
//! already: Stop is always a click away, and only once. `src/command/ComputerBar.tsx`.

use rune::{Cursor, Cx, El, LiveRegion, Tx, el, row, text};
use rune_kit::headless;
use snowkite_core::state::desk::{PanelView, View};
use snowkite_core::state::workspace::computer::{ToComputer, go_to_computer};
use snowkite_core::words::t;

use super::{IconSize, NARROW, app_icon, bar_of, name_of, phase, phase_name, session_of, state_of, stop};
use crate::Snowkite;
use crate::kit::ring;
use crate::theme::sizes;

struct Desk<'a>(&'a mut Snowkite, &'a mut Tx);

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

pub(super) fn bar(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let id = bar_of(app)?;
    let (session, state) = (session_of(app, id)?, state_of(app, id)?);
    let (theme, words) = (&app.look.theme, &t().computer);
    let c = &theme.colors;
    let name = name_of(session);
    let used = state.card.as_ref().map(|card| &card.app).or(state.app.as_ref());
    let used_name = used.map_or(words.tab, |app| &app.name);
    let word = phase_name(state);
    let narrow = cx.window_width() < NARROW;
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
        .child(app_icon(app, id, used, IconSize::Small))
        .child(text(used_name.to_owned()).font(sizes::STRONG).color(c.text).truncate().min_w(0.0).shrink())
        .child(phase(state, theme))
        .children((!narrow).then(|| {
            // it gives way first
            let name = text(name.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().min_w(0.0).shrink();
            row().grow(1.0).min_w(0.0).shrink_by(9.0).justify_end().child(name)
        }));
    let said = headless::Button::new(ring(said, theme))
        .label(format!("{used_name}, {word}, {name}"))
        .description((words.open_tab)(name))
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| go_to_computer(&to, &mut Desk(app, tx)))
        .build();
    // over a dialog too, which keeps the keyboard and stays open. Stop alone: a message at the top still shows over the rest
    let stop = row().raise().modal_exempt(true).radius(sizes::RADIUS_MD).fill(c.work).child(stop("computer-bar-stop", id, narrow, theme).preserve_focus_on_press(true));
    let bar = row()
        .key("computer-bar")
        .role("region")
        .label(words.tab)
        .w_full()
        .pl(sizes::SPACE_3)
        .pr(6.0)
        .py(6.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_LG)
        .fill(c.work)
        .border(sizes::BORDER, c.border)
        .child(said)
        // a button is read as a whole: its state is said here as it changes
        .child(el().absolute(0.0, 0.0).size(1.0, 1.0).role("status").label(word).live_region(LiveRegion::Polite))
        .child(stop);
    Some(bar)
}
