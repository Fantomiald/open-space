//! The field where what an agent is to make is described (`src/command/DescribeField.tsx`).

use rune::{El, TextEdit, Tx, el, row};
use rune_kit::headless::text_field::TextField;
use snowkite_core::protocol::SessionState;
use snowkite_core::rules::js;
use snowkite_core::state::desk::View;
use snowkite_core::state::teams::writer::{Step, TeamWriter};

use crate::kit::{Button, Tone, icon_button};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The words of a field that describes what an agent is to make.
#[derive(Debug, Clone, Copy)]
pub struct DescribeWords {
    /// in the empty field
    pub title: &'static str,
    /// what the field is read out as, when it is not its title
    pub label: Option<&'static str>,
    pub send: &'static str,
    pub busy: &'static str,
    pub follow: &'static str,
    pub asking: &'static str,
    pub see: &'static str,
}

/// A field, with what one of them has and not the others.
pub(super) struct Describe<'a> {
    pub key: &'a str,
    pub words: DescribeWords,
    pub writer: Option<&'a TeamWriter>,
    pub edit: fn(&mut Snowkite) -> &mut TextEdit,
    pub value: &'a TextEdit,
    pub send: fn(&mut Snowkite, &mut Tx),
    /// its button is always there, with its name on it
    pub named: bool,
    /// how many UTF-16 units it takes
    pub most: usize,
}

/// The light that runs round the field while its agent works, as in the page (`fibre.css`).
const LIGHT: [(f32, f32); 5] = [(0.0, 0.0), (0.72, 0.0), (0.80, 0.15), (0.88, 0.9), (0.92, 0.0)];

/// The field where a mod, or a pipeline, is described, with the state of the agent that writes it (`writer`). What is
/// typed (`value`) is the caller's: `edit` gives it to be changed, `send` is called with it. The keys of its parts are
/// `<key>`, `<key>-send`, `<key>-follow` and `<key>-see`; it is as wide as its parent.
pub fn describe(
    app: &Snowkite,
    key: &str,
    words: DescribeWords,
    writer: Option<&TeamWriter>,
    value: &TextEdit,
    edit: fn(&mut Snowkite) -> &mut TextEdit,
    send: fn(&mut Snowkite, &mut Tx),
) -> El {
    Describe { key, words, writer, edit, value, send, named: false, most: usize::MAX }.build(app)
}

/// Shows the session of an agent, in the place of the page.
pub(super) fn follow(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.set_view(View::Focus));
    app.show(id, tx);
    // the button goes away with the keyboard, which would fall on the first session beside it
    tx.focus_when_shown_in(format!("s-{id}"), "message", false);
}

impl Describe<'_> {
    pub fn build(self, app: &Snowkite) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let (words, key) = (self.words, self.key);
        let session = self.writer.and_then(|writer| writer.session_id.as_deref()).and_then(|id| app.state.sessions().iter().find(|each| each.id == id));
        let writing = self.writer.filter(|writer| writer.step == Step::Writing);
        let asking = writing.is_some() && session.is_some_and(|session| session.state == SessionState::Perm);
        let busy = writing.is_some() && !asking;
        let empty = js::trim(&self.value.text).is_empty();
        let answered =
            writing.is_none() && self.value.text.is_empty() && session.is_some() && self.writer.is_some_and(|writer| matches!(writer.step, Step::Unchanged | Step::Failed));

        let asked = writing.map(|writer| TextEdit::new(&writer.request));
        let input = TextField::input(asked.as_ref().unwrap_or(self.value), sizes::BODY)
            .key(key.to_owned())
            .label(words.label.unwrap_or(words.title))
            .placeholder(words.title, c.text_muted);
        let input = if writing.is_some() {
            input.read_only(true).build().color(c.text_muted)
        } else {
            let (edit, send, most) = (self.edit, self.send, self.most);
            let input = input.on_edit(edit).on_change(move |app: &mut Snowkite, _: &mut Tx| cut(edit(app), most));
            let field = key.to_owned();
            // Enter takes the keyboard from a field of one line: the next one can be described at once
            let submit = move |app: &mut Snowkite, tx: &mut Tx| {
                send(app, tx);
                tx.focus(field.clone(), false);
            };
            input.on_submit(submit).build().color(c.text)
        };
        let input = input.no_focus_ring().grow(1.0).min_w(0.0);

        let shown = session.map(|session| session.id.clone());
        let see = move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(id) = &shown {
                follow(app, id, tx);
            }
        };
        let mut body =
            row().key(format!("{key}-box")).w_full().h(44.0).pl(14.0).pr(7.0).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
        body = body.focus_within_ring(1.0, -1.0, c.accent.alpha(0.6)).busy(busy);
        body = body.child(icons::sized(icons::sparkles(), sizes::ICON_SM).color(c.text_muted)).child(input);
        if busy {
            body = body.child(el().size(0.0, 0.0).role("status").label(words.busy));
            body = body.child(icon_button(format!("{key}-follow"), words.follow, icons::starting()).disabled(session.is_none()).on_press(see).build(theme));
            let light = LIGHT.map(|(at, alpha)| (at, c.text.alpha(alpha)));
            body = body.child(icons::fibre::fibre(&light, 1.0, sizes::RADIUS_LG, 3.2));
        } else if asking || answered {
            body = body.child(Button::new(format!("{key}-see"), if asking { words.asking } else { words.see }).on_press(see).build(theme).shrink_by(0.0));
        }
        if writing.is_none() && self.named {
            body = body.child(Button::new(format!("{key}-send"), words.send).tone(Tone::Primary).disabled(empty).on_press(self.send).build(theme).shrink_by(0.0));
        } else if writing.is_none() && !empty {
            body = body.child(icon_button(format!("{key}-send"), words.send, icons::send_up()).tone(Tone::Primary).on_press(self.send).build(theme));
        }
        el().w_full().radius(sizes::RADIUS_LG).focus_within_ring(3.0, 0.0, c.accent.alpha(0.14)).child(body)
    }
}

/// Takes what is typed past `most` UTF-16 units off, as a field of the page does; not while a letter is composed.
fn cut(edit: &mut TextEdit, most: usize) {
    if edit.preedit().is_none() && js::len(&edit.text) > most {
        edit.replace_text(js::head(&edit.text, most));
    }
}
