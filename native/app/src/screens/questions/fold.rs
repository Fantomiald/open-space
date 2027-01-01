//! A request put aside: one line, and its card again once pressed.

use rune::{Cursor, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{PermissionPrompt, Session};
use snowkite_core::state::list::labels::permission_title;
use snowkite_core::state::list::session_line::plain;
use snowkite_core::words::t;

use crate::kit::{icon_button, ring};
use crate::screens::shared::marks::session_pin;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub fn is_folded(app: &Snowkite, request: &str) -> bool {
    app.questions.folded.contains(request)
}

fn turn(app: &mut Snowkite, request: &str) {
    if !app.questions.folded.remove(request) {
        app.questions.folded.insert(request.to_owned());
    }
}

/// Puts a request aside, or brings it back.
pub fn arrow(key: &str, folded: bool, off: bool, theme: &Theme, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let said = &t().composer.permission;
    let icon = if folded { icons::chevron_right() } else { icons::chevron_down() };
    icon_button(format!("fold-{key}"), if folded { said.unfold } else { said.fold }, icon).small().disabled(off).on_press(press).build(theme).expanded(!folded)
}

/// `card` with its arrow in its corner, over what scrolls.
pub fn foldable(card: El, request: &str, off: bool, theme: &Theme) -> El {
    let of = request.to_owned();
    let arrow = arrow(request, false, off, theme, move |app, _| turn(app, &of));
    let arrow = row().absolute(0.0, sizes::SPACE_2).w_full().pr(sizes::SPACE_2).justify_end().child(el().radius(sizes::RADIUS_SM).fill(theme.typed_in()).child(arrow));
    col().w_full().min_h(0.0).shrink().child(card).child(arrow)
}

/// The line of a request put aside: what it is, then its first words.
pub fn line(request: &str, mark: El, title: &str, about: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let about = plain(about);
    let chevron = icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted).group_color(c.text);
    let inside =
        row().w_full().min_w(0.0).h(sizes::HEIGHT).pl(sizes::SPACE_2).pr(9.0).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).hover_group();
    let inside = inside
        .child(mark)
        .child(text(title.to_owned()).font(sizes::LABEL).color(c.permission).truncate().shrink_by(0.0).max_w(220.0).a11y_hidden())
        .child(text(about.clone()).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).flex_basis(0.0).min_w(0.0).a11y_hidden())
        .child(el().shrink_by(0.0).child(chevron));
    let (of, said) = (request.to_owned(), format!("{title} {about}"));
    let button = headless::Button::new(ring(inside, theme).key(format!("unfold-{request}"))).label(said.trim_end().to_owned()).expanded(false);
    row().w_full().padding(sizes::SPACE_1).child(button.on_press(move |app: &mut Snowkite, _: &mut Tx| turn(app, &of)).build())
}

/// What a request says in a few words.
pub fn summary(prompt: &PermissionPrompt) -> (String, String) {
    if prompt.secrets.is_some() {
        let count = prompt.secrets.as_ref().map_or(0, Vec::len) + prompt.keys.as_ref().map_or(0, |keys| keys.stored.len());
        return ((t().composer.secrets.asks_count)(count as f64), prompt.detail.clone());
    }
    match prompt.questions.as_deref().and_then(<[_]>::first) {
        Some(first) => (t().composer.question.question.to_owned(), first.question.clone()),
        None => (permission_title(&prompt.tool).to_owned(), prompt.detail.clone()),
    }
}

pub(super) fn of_session(app: &Snowkite, session: &Session, prompt: &PermissionPrompt) -> El {
    let theme = &app.look.theme;
    let pin = session_pin(&format!("fold-pin-{}", session.id), session, app.state.store.seen(), false, None, false, theme);
    let (title, about) = summary(prompt);
    line(&prompt.request_id, pin, &title, &about, theme)
}
