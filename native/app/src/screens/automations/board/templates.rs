//! The automations to start from: one pressed opens the panel, filled in.

use rune::{Cursor, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{TriggerInput, TriggerKind};
use snowkite_core::words::AutomataBoardTemplates;
use snowkite_core::words::t;

use super::list::{APART, heading_under};
use super::runs::MEDIUM;
use super::{Board, create};
use crate::icons::tools::tool_mark;
use crate::kit::{Choice, digits, frames, segmented};
use crate::screens::shared::place::Room;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const CATEGORIES: [&str; 6] = ["all", "watch", "code", "security", "team", "product"];
/// How high a card is at the least, its padding left out.
const HIGH: f32 = 94.0;

fn category_icon(category: &str) -> El {
    match category {
        "watch" => icons::activity(),
        "code" => icons::code(),
        "security" => icons::permission(),
        "product" => icons::trend(),
        _ => icons::automaton(),
    }
}

pub(super) fn draw(board: &Board, room: Room) -> El {
    let above = if board.state.triggers.is_empty() { 28.0 } else { APART };
    let words = &t().automata.board;
    let category = board.app.automations.category;
    let choices = CATEGORIES.iter().map(|each| Choice::new(*each, words.categories.get(each).unwrap_or(each))).collect();
    let choice = segmented("auto-category", words.start, choices, Some(category)).on_choose(|app: &mut Snowkite, at, _: &mut Tx| app.automations.category = at);
    let shown = words.templates.iter().filter(|each| category == 0 || each.category == CATEGORIES[category]);
    let cards = frames::tiles(shown.map(|each| card(board, each)).collect(), room.cards()).key("auto-templates").role("list").label(words.start);
    col().w_full().child(heading_under(above, words.start, None, Some(choice.build(board.theme)), board.theme)).child(cards)
}

fn card(board: &Board, template: &'static AutomataBoardTemplates) -> El {
    let c = &board.theme.colors;
    let mark = match template.logo {
        "" => icons::sized(category_icon(template.category), sizes::ICON_SM).color(c.text_secondary),
        logo => tool_mark(logo, 18.0, true, c.text),
    };
    let mark = row().size(32.0, 32.0).shrink_by(0.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(mark);
    let name = row().w_full().gap(10.0).items_center().child(mark).child(text(template.name).font(MEDIUM).color(c.text).truncate().shrink());
    let about = text(template.about).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
    let (icon, when) = match template.cron {
        "" => (icons::webhook(), template.when.to_owned()),
        cron => (icons::clock(), board.clock.schedule(&TriggerInput { kind: TriggerKind::Cron, cron: cron.to_owned(), ..TriggerInput::default() })),
    };
    let small = |words: String| digits(text(words).font(sizes::SMALL).color(c.text_muted).truncate());
    let foot = row().w_full().gap(6.0).items_center().child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(small(when.clone()).shrink());
    let foot = foot.child(el().grow(1.0)).children((!template.needs.is_empty()).then(|| small((t().automata.board.with_tool)(template.needs)).shrink_by(0.0)));
    let inside = col().w_full().min_h(HIGH).grow(1.0).gap(8.0).child(name).child(about).child(el().grow(1.0)).child(foot).a11y_hidden();
    let body = frames::block(board.theme).key(format!("template-{}", template.id)).grow(1.0).padding(14.0).hover_border(c.tint_4);
    let body = body.cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(inside);
    let press = move |app: &mut Snowkite, _: &mut Tx| create(app, Some(template.id));
    headless::Button::new(body).label(template.name).description(format!("{} {when}", template.about)).on_press(press).build()
}
