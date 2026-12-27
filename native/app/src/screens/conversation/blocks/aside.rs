//! The answer to a question asked aside of a session (/btw), above its message box: written as it comes, never part of
//! the conversation. Once answered it can be replied to; closing it takes back a question still being answered
//! (`src/command/AsidePanel.tsx`).

use rune::{El, LiveRegion, LoopSpec, ScrollSpec, TextStyle, Tx, col, el, row, text};
use snowkite_core::protocol::{Aside, AsideState, ClientMessage};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::words::t;

use super::session;
use crate::kit::{Field, icon_button};
use crate::screens::shared::media::{Prose, copied};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The most of the window it takes.
const TALLEST: f32 = 0.4;
/// What fades at the edges of what scrolls.
const FADE: f32 = 8.0;

fn reply(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let question = app.blocks.replies.get(id).map(|edit| edit.text.trim().to_owned()).unwrap_or_default();
    let message = ClientMessage::Aside { session_id: id.to_owned(), question: question.clone(), follow: Some(true) };
    if !question.is_empty()
        && app.act(tx, |desk| desk.send(&message))
        && let Some(edit) = app.blocks.replies.get_mut(id)
    {
        edit.clear();
    }
}

/// A question that follows the first: on the user's side, as in the conversation.
fn followed(app: &Snowkite, key: String, words: &str) -> El {
    let c = &app.look.theme.colors;
    let words = text(words.to_owned()).font(sizes::BODY).color(c.text).selectable(true).wrap().wrap_anywhere();
    let bubble = col().key(key).shrink().min_w(0.0).px(sizes::SPACE_3).py(5.0).radius(sizes::RADIUS_LG).fill(c.bubble_mine).border(1.0, c.bubble_mine_edge).child(words);
    row().w_full().justify_end().child(row().w_frac(0.85).justify_end().child(bubble))
}

/// Being answered, with nothing written yet.
fn thinking(app: &Snowkite, name: &str) -> El {
    let c = &app.look.theme.colors;
    let said = (t().session.feed.thinking)(name);
    let beat = |late| LoopSpec { delay: late, ..LoopSpec::opacity(1.2, 0.0, 0.3, 1.0) };
    let mark = row().role("img").label(said);
    if app.look.choice().terminal_thread {
        return mark.pl(sizes::SPACE_2).child(text("✶").font(sizes::READING).color(c.accent).a11y_hidden().looping(beat(0.0)));
    }
    let dots = [0.0, 0.15, 0.3].map(|late| el().size(6.0, 6.0).radius(3.0).fill(c.text_muted).looping(beat(late)));
    mark.w_fit().gap(4.0).px(sizes::SPACE_3).py(sizes::SPACE_2).radius(sizes::RADIUS_MD).fill(c.canvas).children(dots)
}

fn head(app: &Snowkite, id: &str, aside: &Aside, question: &str) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.aside;
    let tag = TextStyle { weight: sizes::SEMIBOLD, ..sizes::LABEL };
    let tag = row().h(sizes::BADGE).px(sizes::SPACE_2).items_center().radius(sizes::BADGE / 2.0).fill(c.accent_soft).child(text(words.title).font(tag).color(c.accent));
    let session = id.to_owned();
    let close = icon_button(format!("aside-{id}-close"), words.close, icons::sized(icons::close(), sizes::ICON_MD))
        .help(if aside.state == AsideState::Asking { words.withdraw } else { words.close_title })
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::AsideClose { session_id: session.clone() }));
        });
    let asked = text(question.to_owned()).font(sizes::BODY).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    row().w_full().h(sizes::CONTROL).gap(sizes::SPACE_2).items_center().child(tag).child(asked).child(close.build(theme))
}

/// `window`: the height of the window it is in.
pub(super) fn view(app: &Snowkite, id: &str, window: f32) -> Option<El> {
    let aside = app.state.store.aside(id)?;
    let session = session(app, id)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.aside;
    let earlier = aside.earlier.as_deref().unwrap_or_default();
    // in its own terminal, when the user asks for it
    let answer = |at: usize, text: &str, writing: bool| Prose::new(&format!("aside-{id}-{at}"), text).run_in(id).writing(writing).build(app);
    let mut said = vec![];
    for (at, exchange) in earlier.iter().enumerate() {
        said.extend((at > 0).then(|| followed(app, format!("aside-{id}-asked-{at}"), &exchange.question)));
        said.push(answer(at, &exchange.answer, false));
    }
    if !earlier.is_empty() {
        said.push(followed(app, format!("aside-{id}-asked-{}", earlier.len()), &aside.question));
    }
    said.push(if aside.answer.is_empty() {
        row().w_full().child(thinking(app, display_name(&session.name, session.title.as_deref())))
    } else if aside.state == AsideState::Failed {
        // why there is no answer, in the server's words: quieter than one
        text(aside.answer.clone()).key(format!("aside-{id}-failed")).font(sizes::BODY).color(c.text_muted).selectable(true).wrap().wrap_anywhere().w_full()
    } else {
        answer(earlier.len(), &aside.answer, aside.state == AsideState::Asking)
    });
    // a selection over several answers keeps the addresses of their links
    let source = earlier.iter().map(|exchange| exchange.answer.as_str()).chain([aside.answer.as_str()]).collect::<Vec<_>>().join("\n\n");
    let said = col().w_full().py(FADE).gap(sizes::SPACE_2).selection_group(true).selection_copy(move |selection| copied(selection, &source)).children(said);
    let body = col().key(format!("aside-{id}-body")).w_full().shrink().min_h(0.0).scroll(ScrollSpec::default()).scroll_edge_fade(FADE).child(said);
    let field = (aside.state == AsideState::Answered).then(|| {
        let empty = rune::TextEdit::default();
        let (edited, sent) = (id.to_owned(), id.to_owned());
        let field = Field::new(format!("aside-{id}-reply"), words.reply_label, app.blocks.replies.get(id).unwrap_or(&empty))
            .placeholder(words.reply)
            .tall()
            .on_edit(move |app: &mut Snowkite| app.blocks.replies.entry(edited.clone()).or_default())
            .on_submit(move |app: &mut Snowkite, tx: &mut Tx| reply(app, &sent, tx));
        row().w_full().child(field.build(theme))
    });
    let panel = col()
        .key(format!("aside-{id}"))
        .role("region")
        .label(words.label)
        .live_region(LiveRegion::Polite)
        .w_full()
        .max_h((window * TALLEST).floor())
        .px(13.0)
        .pt(9.0)
        .pb(13.0)
        .radius(sizes::RADIUS_LG)
        .fill(c.field)
        .border(1.0, c.tint_3)
        .child(head(app, id, aside, earlier.first().map_or(&aside.question, |first| &first.question)))
        .child(body)
        .children(field);
    Some(col().w_full().px(sizes::SPACE_4).pb(sizes::SPACE_2).child(panel))
}
