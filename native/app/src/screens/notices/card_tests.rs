use rune::{Cx, El, el};
use serde_json::Value;

use super::test_help::{a11y, click, runtime, show_star};
use crate::Atrium;

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(super::cards_with_ready(app, Some("1.2.3".to_owned()), cx).unwrap_or_else(el))
}

#[test]
fn a_ready_update_comes_before_the_star_and_later_clears_the_armed_turn() {
    let mut rt = runtime(view, 1200.0, 900.0);
    show_star(&mut rt, "a");
    let words = &atrium_core::words::t().common;
    let card = a11y(&rt, "update-card");
    assert_eq!(card["role"], "complementary");
    assert_eq!(card["name"], words.app_card.title);
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")));
    click(&mut rt, "update-card-later");
    assert_eq!(rt.state.state.desk.kept("update-card").and_then(Value::as_str), Some("1.2.3"));
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("update-card")));
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")), "dismissing clears the finished turn being looked at");
}

#[test]
fn the_card_has_the_pages_width_and_bottom_right_geometry() {
    let mut wide = runtime(view, 900.0, 900.0);
    show_star(&mut wide, "a");
    let [x, _, width, height] = wide.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!((x, width), (900.0 - 16.0 - 320.0, 320.0));
    let [_, y, _, _] = wide.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!(y + height, 900.0 - 16.0);

    let mut narrow = runtime(view, 600.0, 900.0);
    show_star(&mut narrow, "a");
    let [x, _, width, _] = narrow.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!((x, width), (8.0, 600.0 - 16.0));
}
