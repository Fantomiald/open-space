use super::{Bench, Desk, page};
use crate::icons;
use crate::kit::{Choice, Slider, segmented, switch};
use rune::{Cx, El, Key, row};

fn views() -> Vec<Choice> {
    vec![
        Choice::new("list", "Liste").icon(icons::columns()),
        Choice::new("graph", "Graphe"),
        Choice::new("room", "Salon").count("3", true),
        Choice::new("off", "Indisponible").disabled(true),
    ]
}

fn view(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let t = &desk.theme;
    page([
        segmented("views", "Vue", views(), Some(desk.chosen)).tabs().on_choose(|desk: &mut Desk, at, _| desk.chosen = at).build(t),
        segmented("kinds", "Sorte", views(), Some(desk.chosen)).disabled(desk.off).on_choose(|desk: &mut Desk, at, _| desk.chosen = at).build(t),
        switch("sound", "Son", desk.on).disabled(desk.off).on_change(|desk: &mut Desk, on, _| desk.on = on).build(t),
        Slider::new("volume", "Volume", desk.value, 0.0..=10.0).step(1.0).disabled(desk.off).on_change(|desk: &mut Desk, value, _| desk.value = value).build(t),
    ])
}

#[test]
fn a_segmented_control_is_one_stop_of_the_keyboard_and_its_arrows_choose() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.key(Key::Tab);
    bench.key(Key::Right);
    assert_eq!(bench.rt.state.chosen, 1);
    bench.key(Key::Right);
    bench.key(Key::Right);
    assert_eq!(bench.rt.state.chosen, 0, "round, past the one that is off");
    bench.key(Key::Left);
    assert_eq!(bench.rt.state.chosen, 2);
    let tab = bench.heard("tab", "Salon");
    assert!(tab["states"].to_string().contains("selected"), "{tab}");
    bench.key(Key::Tab);
    bench.key(Key::Tab);
    assert_eq!(bench.focused().as_deref(), Some("sound"), "Tab leaves the group");
}

#[test]
fn a_click_chooses_and_a_choice_that_is_off_is_left_alone() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("views-graph");
    assert_eq!(bench.rt.state.chosen, 1);
    bench.click("views-off");
    assert_eq!(bench.rt.state.chosen, 1);
    let radio = bench.heard("radio-button", "Graphe");
    assert!(radio["states"].to_string().contains("checked"), "the value of a setting: {radio}");
    assert!(bench.element("kinds-graph").rect[2] > 50.0, "as wide as its words");
}

#[test]
fn a_switch_turns_with_the_mouse_space_and_enter() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("sound");
    assert!(bench.rt.state.on);
    bench.space();
    assert!(!bench.rt.state.on);
    bench.key(Key::Enter);
    assert!(bench.rt.state.on);
    let switch = bench.heard("switch", "Son");
    assert!(switch["states"].to_string().contains("checked"), "{switch}");
    let [_, _, w, h] = bench.element("sound").rect;
    assert_eq!((w, h), (26.0, 16.0));
}

#[test]
fn a_slider_moves_by_the_mouse_and_the_arrows_and_stays_in_its_range() {
    let mut bench = Bench::of(Desk::default(), view);
    let [x, y, w, h] = bench.element("volume").rect;
    bench.click_at(x + w / 2.0, y + h / 2.0);
    assert_eq!(bench.rt.state.value, 5.0);
    bench.key(Key::Right);
    assert_eq!(bench.rt.state.value, 6.0);
    bench.key(Key::End);
    bench.key(Key::Right);
    assert_eq!(bench.rt.state.value, 10.0);
    bench.heard("slider", "Volume");
}

/// Escape while the button of the mouse is held: the value of before comes back.
#[test]
fn a_slider_let_go_with_escape_goes_back() {
    let mut bench = Bench::of(Desk { value: 2.0, ..Desk::default() }, view);
    let [x, y, w, h] = bench.element("volume").rect;
    bench.rt.pointer_move(x + w * 0.9, y + h / 2.0);
    bench.rt.pointer_down(x + w * 0.9, y + h / 2.0);
    bench.draw();
    assert_eq!(bench.rt.state.value, 9.0);
    bench.key(Key::Escape);
    assert_eq!(bench.rt.state.value, 2.0);
}

#[test]
fn what_is_disabled_takes_no_click_and_no_key() {
    let mut bench = Bench::of(Desk { off: true, ..Desk::default() }, view);
    for key in ["kinds-graph", "sound", "volume"] {
        bench.click(key);
    }
    bench.key(Key::Tab);
    bench.key(Key::Tab);
    assert_eq!((bench.rt.state.chosen, bench.rt.state.on, bench.rt.state.value), (0, false, 0.0));
}

/// The room is shared by the length of the words, and the longest is cut before the others are.
#[test]
fn long_choices_stay_in_a_narrow_row() {
    let bench = Bench::sized(Desk::default(), (300.0, 200.0), |desk, _| {
        let choices = vec![Choice::new("a", "Autoriser toujours"), Choice::new("b", "Demander à chaque fois"), Choice::new("c", "Non")];
        page([row().w_full().child(segmented("ask", "Permissions", choices, Some(0)).build(&desk.theme))])
    });
    let ends: Vec<f32> = ["ask-a", "ask-b", "ask-c"].map(|key| bench.element(key).rect).map(|[x, _, w, _]| x + w).to_vec();
    assert!(ends.iter().all(|end| *end <= 260.0), "{ends:?}");
    assert!(bench.element("ask-c").rect[2] >= 30.0, "the short one keeps its word");
}

/// In a column that stretches what it holds, a control stays as wide as what it says.
#[test]
fn a_control_is_as_wide_as_its_words_in_a_column() {
    let bench = Bench::of(Desk::default(), |desk, _| {
        let t = &desk.theme;
        let choices = vec![Choice::new("a", "Oui"), Choice::new("b", "Non")];
        rune::col().w_full().children([segmented("ask", "Avis", choices, Some(0)).build(t), crate::kit::Button::new("go", "Envoyer").build(t)])
    });
    for key in ["ask", "go"] {
        assert!(bench.element(key).rect[2] < 120.0, "{key}: {:?}", bench.element(key).rect);
    }
}

#[test]
fn choices_that_cannot_be_made_are_faint_in_a_tray_that_is_not() {
    let bench = Bench::of(Desk { off: true, ..Desk::default() }, |desk, _| {
        page([segmented("kinds", "Sorte", vec![Choice::new("a", "Une"), Choice::new("b", "Deux")], Some(0)).disabled(desk.off).build(&desk.theme)])
    });
    let faint = |key: &str| bench.element(key).opacity * bench.element(key).layer_opacity;
    assert_eq!((faint("kinds"), faint("kinds-a"), faint("kinds-b")), (1.0, 0.4, 0.4));
}
