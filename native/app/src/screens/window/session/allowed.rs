use rune::{Cx, El, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::ClientMessage;
use snowkite_core::words::t;

use crate::kit::{Dialog, icon_button};
use crate::screens::menus::Item;
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

pub struct Shown {
    pub session: String,
    pub window: Option<String>,
}

pub(super) fn item(app: &Snowkite, id: &str) -> Option<Item> {
    let session = super::find(app, id).filter(|session| can(&app.state.store, "forgetAllowed", session.machine.as_deref()))?;
    let count = session.always_allowed.as_ref().map_or(0, Vec::len);
    let of = id.to_owned();
    (count > 0).then(|| {
        Item::new(t().composer.permission.allowed).key("allowed").icon(icons::ready()).badge(count.to_string()).on_select(move |app: &mut Snowkite, tx: &mut Tx| {
            app.session_window.allowed = Some(Shown { session: of.clone(), window: tx.window_key().map(str::to_owned) });
        })
    })
}

fn as_written(rule: &str) -> String {
    let mut letters = rule.chars().peekable();
    let mut written = String::new();
    while let Some(letter) = letters.next() {
        let escaped = letters.next_if(|next| letter == '\\' && matches!(next, '\\' | '(' | ')'));
        written.push(escaped.unwrap_or(letter));
    }
    written
}

pub(super) fn dialog(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> Option<El> {
    let session = super::find(app, &shown.session)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.permission;
    let rules = session.always_allowed.as_deref().unwrap_or_default();
    let mono = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).mono();
    let chips = rules.iter().enumerate().map(|(at, rule)| {
        let message = ClientMessage::ForgetAllowed { session_id: session.id.clone(), rule: rule.clone() };
        let rule = as_written(rule);
        let off = icon_button(format!("allowed-off-{at}"), (words.ask_again)(&rule), icons::remove()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&message));
        });
        let chip =
            row().max_w_full().py(2.0).pl(sizes::SPACE_2).pr(sizes::SPACE_1).gap(sizes::SPACE_1).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.border);
        chip.role("listitem").child(text(rule.replace('\n', " ")).font(mono).color(c.text).truncate().shrink().min_w(0.0).help(rule.clone())).child(off.build(theme))
    });
    let said = |said: &str| text(said.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
    let list = if rules.is_empty() {
        said(words.allowed_none)
    } else {
        row().w_full().flex_wrap().gap(sizes::SPACE_2).role("list").label(words.allowed).children(chips.collect::<Vec<_>>())
    };
    let body = col().w_full().gap(sizes::SPACE_3).child(list).child(said(words.allowed_note));
    Some(Dialog::new("allowed", words.allowed).on_close(|app: &mut Snowkite, _: &mut Tx| app.session_window.allowed = None).child(body).build(theme, cx.window_size()))
}
