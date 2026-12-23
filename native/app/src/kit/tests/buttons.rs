use super::{Bench, Desk, page};
use crate::icons;
use crate::kit::{Button, Tone, icon_button};
use rune::{Cx, El, Key};

fn view(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let t = &desk.theme;
    let save = Button::new("save", "Enregistrer").tone(Tone::Primary).disabled(desk.off).busy(desk.busy).on_press(|desk: &mut Desk| desk.pressed.push("save"));
    let small = Button::new("small", "Annuler").small().on_press(|desk: &mut Desk| desk.pressed.push("small"));
    let close = icon_button("close", "Fermer", icons::close()).on_press(|desk: &mut Desk| desk.pressed.push("close"));
    let why = Button::new("why", "Mettre à jour").refused("Une session travaille encore").on_press(|desk: &mut Desk| desk.pressed.push("why"));
    page([save.build(t), small.build(t), close.build(t), why.build(t)])
}

#[test]
fn a_button_is_pressed_by_the_mouse_enter_and_space() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("save");
    bench.key(Key::Tab);
    assert_eq!(bench.focused().as_deref(), Some("small"), "a click gives it the keyboard, Tab goes to the next one");
    bench.key(Key::Enter);
    bench.space();
    assert_eq!(bench.rt.state.pressed, ["save", "small", "small"]);
}

#[test]
fn a_button_says_its_name_and_role() {
    let bench = Bench::of(Desk::default(), view);
    bench.heard("button", "Enregistrer");
    bench.heard("button", "Fermer");
}

#[test]
fn a_disabled_button_is_out_of_the_way_of_the_keyboard() {
    let mut bench = Bench::of(Desk { off: true, ..Desk::default() }, view);
    bench.click("save");
    bench.key(Key::Tab);
    assert_eq!(bench.focused().as_deref(), Some("small"));
    assert!(bench.rt.state.pressed.is_empty());
    assert!(bench.element("save").disabled);
}

#[test]
fn a_busy_button_keeps_the_keyboard_and_does_nothing_twice() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("save");
    bench.rt.state.busy = true;
    bench.rt.update(|desk, _| desk.busy = true);
    bench.draw();
    bench.click("save");
    bench.key(Key::Enter);
    assert_eq!(bench.focused().as_deref(), Some("save"));
    assert_eq!(bench.rt.state.pressed, ["save"]);
    assert!(bench.heard("button", "Enregistrer").to_string().contains("busy"));
}

#[test]
fn a_button_that_cannot_act_yet_stays_in_the_order_and_says_why() {
    let mut bench = Bench::of(Desk::default(), view);
    for _ in 0..4 {
        bench.key(Key::Tab);
    }
    assert_eq!(bench.focused().as_deref(), Some("why"));
    bench.key(Key::Enter);
    assert!(bench.rt.state.pressed.is_empty());
    assert!(bench.heard("button", "Mettre à jour").to_string().contains("Une session travaille encore"));
}

#[test]
fn a_button_has_the_sizes_of_the_page_and_an_icon_alone_is_square() {
    let bench = Bench::of(Desk::default(), view);
    let size = |key| {
        let [_, _, w, h] = bench.element(key).rect;
        (w, h)
    };
    assert_eq!([size("save").1, size("small").1], [28.0, 24.0]);
    assert_eq!(size("close"), (28.0, 28.0));
}

#[test]
fn the_keyboard_shows_a_ring_and_the_mouse_does_not() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("save");
    assert!(!bench.element("save").focus_visible);
    bench.key(Key::Tab);
    assert!(bench.element("small").focus_visible);
}

/// A long name on a narrow page: the button gives way, its words end with dots and are said in full when pointed at.
#[test]
fn a_long_label_does_not_leave_its_page() {
    let mut bench = Bench::sized(Desk::default(), (200.0, 300.0), |desk, _| {
        page([Button::new("long", "Autoriser toujours dans cette session et les suivantes").icon(icons::check()).build(&desk.theme)])
    });
    let [x, _, w, _] = bench.element("long").rect;
    assert!(x + w <= 160.0, "{x} {w}");
    bench.rt.pointer_move(x + w / 2.0, 54.0);
    bench.wait(2.0);
    assert_eq!(bench.rt.help_tooltip().map(|(words, _)| words), Some("Autoriser toujours dans cette session et les suivantes"));
}
