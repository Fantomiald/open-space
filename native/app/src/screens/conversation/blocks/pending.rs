//! What a session leaves to do, at the top of its message box once its turn is over: its own lines, then what git says
//! of its folder. The cross removes a line for good; Later moves the session down to the ready ones until that changes,
//! and folds the list (`src/command/PendingStrip.tsx`).

use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, Session, SessionState};
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::list::pending::git_summary;
use snowkite_core::state::list::queue::is_working;
use snowkite_core::words::t;

use super::session;
use crate::kit::{Button, digits, icon_button};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// Under this height, a window placed by hand starts with the list folded.
const COMPACT_BELOW: f64 = 520.0;

/// Whether the list starts folded: the window is small, or the session was put off. `window`: the height of the one it
/// is in.
fn starts_folded(app: &Snowkite, session: &Session, window: f32) -> bool {
    let desk = &app.state.desk;
    let ui = desk.ui();
    let id = &session.id;
    let compact = ui.zoomed.as_ref() != Some(id)
        && desk.shown().contains(id)
        && match ui.free.boxes.get(id) {
            Some(placed) => placed.height * f64::from(window) < COMPACT_BELOW,
            None => desk.shown().len() > 1,
        };
    compact || app.state.list.is_put_off(session)
}

fn put_off(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(session) = session(app, id).cloned() else { return };
    let ((), effects) = app.state.edit(|state, effects| state.list.put_off(&session, effects));
    app.apply(effects, tx);
    app.blocks.folded.get_mut().insert(id.to_owned(), true);
}

fn line(icon: El, words: &str, app: &Snowkite) -> El {
    let c = &app.look.theme.colors;
    let said = text(words.to_owned()).font(sizes::BODY).color(c.text_secondary).truncate().grow(1.0).min_w(0.0);
    row().role("listitem").w_full().h(sizes::HEIGHT).gap(sizes::SPACE_2).items_center().hover_group().child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(said)
}

pub(super) fn view(app: &Snowkite, id: &str, window: f32) -> Option<El> {
    let session = session(app, id)?;
    // decided once, as its window opens: a second one opened beside does not fold it
    let folded = *app.blocks.folded.borrow_mut().entry(id.to_owned()).or_insert_with(|| starts_folded(app, session, window));
    let items = session.pending.as_deref().unwrap_or_default();
    let git = session.git.as_ref().and_then(git_summary);
    // what git alone says is in its panel, beside
    let git_beside = items.is_empty() && app.state.desk.ui().panel(id) == PanelView::Changes;
    if (items.is_empty() && git.is_none()) || git_beside || session.state != SessionState::Wait || is_working(session) {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.pending;
    let many = items.len() + usize::from(git.is_some());

    let chevron = icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted);
    let count = digits(text(many.to_string()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::CAPTION }).color(c.text_secondary));
    let visual = row()
        .key(format!("pending-{id}-title"))
        .h(sizes::HEIGHT_SMALL)
        .gap(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_SM)
        .cursor(Cursor::Pointer)
        .hover_group()
        .focus_ring(2.0, 2.0, c.focus)
        .child(if folded { chevron.rotate(-std::f32::consts::FRAC_PI_2) } else { chevron })
        .child(text(words.title).font(sizes::LABEL).color(c.text_secondary).group_color(c.text).a11y_hidden())
        .child(row().min_w(18.0).h(18.0).px(4.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(c.tint_2).child(count).a11y_hidden());
    let toggled = id.to_owned();
    let title = headless::Button::new(visual)
        .label(format!("{} {many}", words.title))
        .expanded(!folded)
        .on_press(move |app: &mut Snowkite, _: &mut Tx| {
            app.blocks.folded.get_mut().insert(toggled.clone(), !folded);
        })
        .build();
    let after = if app.state.list.is_put_off(session) {
        text(words.put_away).font(sizes::SMALL).color(c.text_muted)
    } else {
        let later = id.to_owned();
        Button::new(format!("pending-{id}-later"), words.later)
            .small()
            .help(words.later_title)
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| put_off(app, &later, tx))
            .build(theme)
    };
    let head = row().w_full().h(sizes::HEIGHT_SMALL).gap(sizes::SPACE_2).items_center().justify_between().child(title).child(after);

    let list = (!folded).then(|| {
        let lines = items.iter().map(|item| {
            let (session, line_id) = (id.to_owned(), item.id.clone());
            let dismiss = icon_button(format!("pending-{id}-dismiss-{}", item.id), words.dismiss, icons::sized(icons::close(), sizes::ICON_XS)).small().on_press(
                move |app: &mut Snowkite, tx: &mut Tx| {
                    app.act(tx, |desk| desk.send(&ClientMessage::DismissPending { session_id: session.clone(), id: line_id.clone() }));
                },
            );
            // there when the line is pointed at, or when it has the keyboard
            line(icons::todo(), &item.text, app).key(format!("pending-{id}-{}", item.id)).help(item.text.clone()).child(dismiss.build(theme).group_opacity(0.0, 1.0))
        });
        // no cross: it goes by itself once committed or pushed
        let git = git.as_ref().map(|git| line(icons::branch(), git, app).key(format!("pending-{id}-git")));
        let lines = col().role("list").label(words.title).w_full().children(lines).children(git);
        col().key(format!("pending-{id}-list")).w_full().mt(4.0).max_h(144.0).scroll(ScrollSpec::default()).child(lines)
    });
    let strip = col().key(format!("pending-{id}")).role("region").label(words.title).w_full().pt(8.0).pr(8.0).pl(14.0).pb(if folded { 8.0 } else { 6.0 });
    Some(strip.border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2).child(head).children(list))
}
