use super::{Bench, Desk, page};
use crate::icons;
use crate::kit::frames::{PanelFrame, ResizeHandle, empty, view_bar};
use crate::kit::icon_button;
use rune::{Cx, El, Key, col, row, text};

#[test]
fn a_panel_goes_back_refreshes_and_scrolls_under_its_head() {
    let mut bench = Bench::sized(Desk::default(), (400.0, 300.0), |desk, _| {
        let lines = col().children((0..80).map(|line| text(format!("Ligne {line}"))));
        PanelFrame::new("panel", "Contexte", "12 fichiers")
            .back(|desk: &mut Desk| desk.pressed.push("back"))
            .refresh_named("Actualiser", |desk: &mut Desk| desk.pressed.push("refresh"))
            .build(lines, &desk.theme)
    });
    bench.click("panel-back");
    bench.click("panel-refresh");
    assert_eq!(bench.rt.state.pressed, ["back", "refresh"]);
    bench.heard("region", "Contexte");
}

#[test]
fn the_bar_of_a_view_is_one_line_with_its_controls_in_order() {
    let mut bench = Bench::of(Desk::default(), |desk, _| {
        let button = |key: &str| icon_button(key, key, icons::refresh()).build(&desk.theme);
        page([col().w(400.0).child(view_bar([button("back"), text("a page".to_owned()).grow(1.0), button("more")], &desk.theme).key("bar"))])
    });
    let [x, y, w, h] = bench.element("bar").rect;
    assert_eq!((w, h), (400.0, 44.0));
    let [left, top, side, _] = bench.element("back").rect;
    assert_eq!((left, side, top + side / 2.0), (x + 12.0, 28.0, y + 21.5), "in the middle, over its hairline");
    let [end, _, side, _] = bench.element("more").rect;
    assert_eq!(end + side, x + 400.0 - 8.0);
    bench.key(Key::Tab);
    assert_eq!(bench.focused().as_deref(), Some("back"));
    bench.key(Key::Tab);
    assert_eq!(bench.focused().as_deref(), Some("more"));
}

#[test]
fn an_empty_place_has_an_icon_a_title_and_what_to_do() {
    let bench = Bench::of(Desk::default(), |desk, _| empty(icons::pipeline(), "Aucun pipeline", Some("Décris ce qu’il doit faire."), &desk.theme));
    bench.heard("label", "Aucun pipeline");
    bench.heard("label", "Décris ce qu’il doit faire.");
}

fn split(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let handle = ResizeHandle::new("grip", "Redimensionner", desk.value, 160.0..=400.0)
        .on_move(|desk: &mut Desk, to, _| desk.value = to)
        .on_end(|desk: &mut Desk, _| desk.pressed.push("end"))
        .on_reset(|desk: &mut Desk, _| desk.value = 200.0);
    row().w_full().h_full().child(col().key("list").w(desk.value).h_full()).child(handle.build(&desk.theme))
}

#[test]
fn a_handle_is_dragged_nudged_and_reset() {
    let mut bench = Bench::of(Desk { value: 300.0, ..Desk::default() }, split);
    let [x, _, w, _] = bench.element("grip").rect;
    let x = x + w / 2.0;
    bench.rt.pointer_move(x, 400.0);
    bench.rt.pointer_down(x, 400.0);
    for to in [20.0, 300.0, 80.0] {
        bench.rt.pointer_move(x + to, 400.0);
        bench.draw();
    }
    assert_eq!(bench.rt.state.value, 380.0, "it follows the pointer");
    assert!(bench.rt.state.pressed.is_empty());
    bench.rt.pointer_up(x + 80.0, 400.0);
    bench.draw();
    assert_eq!(bench.rt.state.pressed, ["end"]);
    bench.key(Key::Tab);
    bench.key(Key::Left);
    assert_eq!(bench.rt.state.value, 364.0);
    bench.key(Key::Enter);
    assert_eq!(bench.rt.state.value, 200.0);
    for _ in 0..4 {
        bench.key(Key::Left);
    }
    assert_eq!(bench.rt.state.value, 160.0, "no smaller than it may be");
    bench.heard("splitter", "Redimensionner");
}

/// Escape, or the window that goes behind: the width of before comes back.
#[test]
fn a_drag_that_is_cut_short_goes_back() {
    let mut bench = Bench::of(Desk { value: 300.0, ..Desk::default() }, split);
    let [x, _, w, _] = bench.element("grip").rect;
    bench.rt.pointer_move(x + w / 2.0, 400.0);
    bench.rt.pointer_down(x + w / 2.0, 400.0);
    bench.rt.pointer_move(x + w / 2.0 + 60.0, 400.0);
    bench.draw();
    bench.key(Key::Escape);
    assert_eq!((bench.rt.state.value, bench.rt.state.pressed.len()), (300.0, 1));
}
