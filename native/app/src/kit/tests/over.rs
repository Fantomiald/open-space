use super::{Bench, Desk, WINDOW, page};
use crate::kit::{Button, Dialog, Field, Opt, Popover, dress, over, select};
use rune::{Cx, El, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Tx, col, el, row, text};

fn shift_tab(bench: &mut Bench) {
    bench.with(Key::Tab, Mods { shift: true, ..Mods::default() });
}

fn a_dialog(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let t = &desk.theme;
    let ask = Button::new("ask", "Supprimer").on_press(|desk: &mut Desk| desk.open = true);
    let mut layer = vec![];
    if desk.open {
        let yes = Button::new("yes", "Oui").on_press(|desk: &mut Desk| desk.pressed.push("yes")).build(t);
        let no = Button::new("no", "Non").on_press(|desk: &mut Desk| desk.open = false).build(t);
        layer.push(
            Dialog::new("sure", "Supprimer la session ?")
                .child(Field::new("why", "Pourquoi", &desk.name).on_edit(|desk: &mut Desk| &mut desk.name).build(t))
                .actions([yes, if desk.on { no.autofocus() } else { no }])
                .locked(desk.busy)
                .on_close(|desk: &mut Desk, _| desk.open = false)
                .build(t, WINDOW),
        );
    }
    over(page([Button::new("before", "Avant").on_press(|desk: &mut Desk| desk.pressed.push("before")).build(t), ask.build(t)]), layer)
}

#[test]
fn a_dialog_keeps_the_keyboard_and_gives_it_back() {
    let mut bench = Bench::of(Desk::default(), a_dialog);
    bench.key(Key::Tab);
    bench.key(Key::Tab);
    bench.key(Key::Enter);
    let mut seen = vec![];
    for _ in 0..5 {
        seen.push(bench.focused().expect("something has the keyboard"));
        bench.key(Key::Tab);
    }
    assert_eq!(seen, ["why", "yes", "no", "sure-close", "why"], "round and round, never on the page behind");
    shift_tab(&mut bench);
    shift_tab(&mut bench);
    assert_eq!(bench.focused().as_deref(), Some("sure-close"));
    bench.key(Key::Escape);
    assert!(bench.find("sure-dialog").is_none());
    assert_eq!(bench.focused().as_deref(), Some("ask"));
}

/// The key is still down when the dialog comes: it is not a press on what it finds there.
#[test]
fn enter_that_opens_a_dialog_does_not_press_its_first_button() {
    fn only_buttons(desk: &Desk, _: &mut Cx<Desk>) -> El {
        let t = &desk.theme;
        let ask = Button::new("ask", "Supprimer").on_press(|desk: &mut Desk| desk.open = true).build(t);
        let yes = Button::new("yes", "Oui").on_press(|desk: &mut Desk| desk.pressed.push("yes")).build(t);
        let dialog = Dialog::new("sure", "Supprimer ?").actions([yes]).on_close(|desk: &mut Desk, _| desk.open = false).build(t, WINDOW);
        over(page([ask]), desk.open.then_some(dialog))
    }
    let mut bench = Bench::of(Desk::default(), only_buttons);
    bench.key(Key::Tab);
    bench.key(Key::Enter);
    // the key stays down
    for _ in 0..3 {
        let held = PhysicalInput::Key { key: PhysicalKeyCode::Enter, mods: Mods::default(), pressed: true, repeat: true, text: None, consumed_mods: Mods::default() };
        bench.rt.physical_key_input(held, KeyEvent { key: Key::Enter, mods: Mods::default() }, None);
        bench.draw();
    }
    assert_eq!(bench.focused().as_deref(), Some("yes"));
    assert!(bench.rt.state.pressed.is_empty() && bench.rt.state.open);
}

#[test]
fn the_action_a_dialog_marks_has_the_keyboard_first() {
    let mut bench = Bench::of(Desk { on: true, ..Desk::default() }, a_dialog);
    bench.click("ask");
    assert_eq!(bench.focused().as_deref(), Some("no"));
}

#[test]
fn a_dialog_closes_by_its_cross_and_by_a_click_outside_but_not_inside() {
    let mut bench = Bench::of(Desk::default(), a_dialog);
    bench.click("ask");
    let [x, y, w, h] = bench.element("sure-dialog").rect;
    assert_eq!((x + w / 2.0, w), (500.0, 544.0));
    bench.click_at(x + 20.0, y + h - 5.0);
    assert!(bench.rt.state.open);
    let [cross, top, side, _] = bench.element("sure-close").rect;
    assert_eq!((cross + side, top), (x + w - 12.0, y + (crate::kit::over::HEAD - 28.0) / 2.0), "at the top right");
    bench.click("sure-close");
    assert!(!bench.rt.state.open);
    bench.click("ask");
    bench.click_at(5.0, 5.0);
    assert!(!bench.rt.state.open);
    assert!(bench.rt.state.pressed.is_empty(), "nothing behind it was pressed");
    bench.click("ask");
    let heard = bench.heard("dialog", "Supprimer la session ?");
    assert!(heard.to_string().contains("modal"), "{heard}");
}

/// What it does is not over: neither Escape nor a click takes it away with its answer.
#[test]
fn a_locked_dialog_stays() {
    let mut bench = Bench::of(Desk { busy: true, ..Desk::default() }, a_dialog);
    bench.click("ask");
    bench.key(Key::Escape);
    bench.click_at(5.0, 5.0);
    bench.click("sure-close");
    assert!(bench.rt.state.open);
}

#[test]
fn a_dialog_taller_than_the_window_scrolls_and_keeps_its_actions_in_sight() {
    let bench = Bench::sized(Desk::default(), (420.0, 400.0), |desk, _| {
        let tall = col().children((0..60).map(|line| text(format!("Ligne {line}"))));
        let ok = Button::new("ok", "D’accord").build(&desk.theme);
        over(page([]), [Dialog::new("news", "Quoi de neuf").child(tall).actions([ok]).build(&desk.theme, (420.0, 400.0))])
    });
    let [x, y, w, h] = bench.element("news-dialog").rect;
    assert!(x >= 12.0 && x + w <= 408.0 && y >= 12.0 && y + h <= 388.0, "{:?}", [x, y, w, h]);
    let [_, top, _, height] = bench.element("ok").rect;
    assert!(top + height < y + h);
}

/// A button at a corner of the window, and what it opens.
fn a_popover(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let t = &desk.theme;
    let mut layer = vec![];
    let button = Button::new("more", "Plus").on_press(|desk: &mut Desk| desk.open = !desk.open).build(t);
    let inside = || col().w(200.0).child(Button::new("inside", "Dedans").on_press(|desk: &mut Desk| desk.pressed.push("inside")).build(t));
    let menu = Popover::new("menu", "Session", button, desk.open).on_close(|desk: &mut Desk, _| desk.open = false).content(inside).build(t, &mut layer);
    let (left, top) = desk.place;
    over(col().w_full().h_full().child(row().absolute(left, top).child(menu)), layer)
}

#[test]
fn a_popover_is_under_its_button_or_above_it_and_stays_in_the_window() {
    for (place, above) in [((400.0, 40.0), false), ((400.0, 760.0), true), ((0.0, 40.0), false), ((940.0, 760.0), true)] {
        let mut bench = Bench::of(Desk { place, ..Desk::default() }, a_popover);
        bench.click("more");
        let [_, button, _, height] = bench.element("more").rect;
        let [x, y, w, h] = bench.element("menu-content").rect;
        assert!(x >= 4.0 && x + w <= 996.0, "{place:?}: {x} {w}");
        if above {
            assert_eq!(y + h, button - 4.0, "{place:?}");
        } else {
            assert_eq!(y, button + height + 4.0, "{place:?}");
        }
    }
}

#[test]
fn a_popover_closes_by_escape_and_outside_and_gives_the_keyboard_back() {
    let mut bench = Bench::of(Desk { place: (400.0, 40.0), ..Desk::default() }, a_popover);
    bench.key(Key::Tab);
    bench.key(Key::Enter);
    assert_eq!(bench.focused().as_deref(), Some("inside"));
    assert!(bench.rt.state.pressed.is_empty());
    bench.key(Key::Escape);
    assert!(!bench.rt.state.open);
    assert_eq!(bench.focused().as_deref(), Some("more"));
    bench.click("more");
    bench.click("inside");
    assert_eq!((bench.rt.state.open, bench.rt.state.pressed.len()), (true, 1));
    bench.click_at(20.0, 700.0);
    assert!(!bench.rt.state.open);
}

fn a_select(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let options = vec![
        Opt::new("low", "low"),
        Opt::new("high", "high").group("Plus lents").detail("Réfléchit plus longtemps"),
        Opt::new("gone", "Un modèle retiré au nom interminable qui ne tient pas dans la case").group("Plus lents").disabled(true),
        Opt::new("max", "max").group("Plus lents"),
    ];
    let mut layer = vec![];
    let menu = select("effort", "Effort", options, Some(&desk.picked), desk.open)
        .disabled(desk.off)
        .on_open(|desk: &mut Desk, open, _| desk.open = open)
        .on_choose(|desk: &mut Desk, id, _| desk.picked = id.to_owned())
        .build(&desk.theme, &mut layer);
    over(page([col().w(180.0).child(menu)]), layer)
}

#[test]
fn a_select_opens_on_its_value_and_the_keyboard_chooses() {
    let mut bench = Bench::of(Desk { picked: "low".into(), ..Desk::default() }, a_select);
    bench.key(Key::Tab);
    bench.key(Key::Enter);
    assert!(bench.rt.state.open);
    assert_eq!(bench.focused().as_deref(), Some("effort-option-low"));
    bench.key(Key::Down);
    bench.key(Key::Down);
    assert_eq!(bench.focused().as_deref(), Some("effort-option-max"), "past the one that is off");
    bench.key(Key::Enter);
    assert_eq!((bench.rt.state.picked.as_str(), bench.rt.state.open), ("max", false));
    assert_eq!(bench.focused().as_deref(), Some("effort-trigger"));
    let heard = bench.heard("combo-box", "Effort");
    assert_eq!(heard["value"], "max", "{heard}");
}

/// No emptier than its choices, even when a line under one goes to the next line.
#[test]
fn the_list_of_a_select_is_as_tall_as_its_choices() {
    let mut bench = Bench::of(Desk { picked: "low".into(), ..Desk::default() }, a_select);
    bench.click("effort-trigger");
    let [_, top, _, height] = bench.element("effort-content").rect;
    let [_, last, _, tall] = bench.element("effort-option-max").rect;
    assert!((top + height - (last + tall) - 5.0).abs() < 1.5, "{top} {height} {last} {tall}");
}

#[test]
fn a_select_left_by_escape_keeps_its_value() {
    let mut bench = Bench::of(Desk { picked: "low".into(), ..Desk::default() }, a_select);
    bench.click("effort-trigger");
    bench.key(Key::Down);
    bench.key(Key::Escape);
    assert_eq!((bench.rt.state.picked.as_str(), bench.rt.state.open), ("low", false));
}

#[test]
fn a_long_name_stays_in_the_box_of_a_select() {
    let bench = Bench::of(Desk { picked: "gone".into(), ..Desk::default() }, a_select);
    let [_, _, w, h] = bench.element("effort-trigger").rect;
    assert_eq!((w, h), (180.0, 28.0));
}

/// An anchor of this size at this place, in a window of this size, whose tooltip says this.
fn tooltip(anchor: [f32; 4], words: &str, window: (f32, f32), beside: bool) -> [f32; 4] {
    let desk = Desk { place: (anchor[0], anchor[1]), limit: Some(anchor[2] as u64), value: anchor[3], picked: words.to_owned(), on: beside, ..Desk::default() };
    let mut bench = Bench::sized(desk, window, |desk, cx| {
        dress(&desk.theme, cx);
        let (left, top) = desk.place;
        let anchor = el().absolute(left, top).size(desk.limit.unwrap_or_default() as f32, desk.value).help(desk.picked.clone());
        col().w_full().h_full().child(if desk.on { anchor.help_side(rune::Side::Right) } else { anchor })
    });
    bench.rt.pointer_move(anchor[0] + anchor[2] / 2.0, anchor[1] + anchor[3] / 2.0);
    bench.wait(0.2);
    assert!(bench.rt.help_tooltip().is_none(), "not before the pointer rests");
    bench.wait(0.4);
    bench.rt.help_tooltip().expect("a tooltip").1
}

const SCREEN: (f32, f32) = (1000.0, 800.0);

/// a tooltip goes under its anchor, centred on it
#[test]
fn a_tooltip_goes_under_its_anchor_centred_on_it() {
    let [x, y, w, _] = tooltip([400.0, 10.0, 40.0, 30.0], "Fermer la session", SCREEN, false);
    assert!((x + w / 2.0 - 420.0).abs() <= 0.5 && y == 46.0, "{x} {y} {w}");
}

/// a tooltip goes above its anchor when there is no room below
#[test]
fn a_tooltip_goes_above_its_anchor_when_there_is_no_room_below() {
    let [_, y, _, h] = tooltip([400.0, 750.0, 40.0, 30.0], "Fermer la session", SCREEN, false);
    assert_eq!(y + h, 744.0);
}

/// a tooltip that only just fits below stays below
#[test]
fn a_tooltip_that_only_just_fits_below_stays_below() {
    let height = tooltip([400.0, 10.0, 40.0, 30.0], "Fermer", SCREEN, false)[3];
    let last = 800.0 - 8.0 - height - 6.0 - 30.0;
    assert_eq!(tooltip([400.0, last, 40.0, 30.0], "Fermer", SCREEN, false)[1], last + 36.0);
    assert!(tooltip([400.0, last + 1.0, 40.0, 30.0], "Fermer", SCREEN, false)[1] < last);
}

/// a tooltip is pushed back inside the window at its left and right edges
#[test]
fn a_tooltip_is_pushed_back_inside_the_window_at_its_left_and_right_edges() {
    assert_eq!(tooltip([0.0, 10.0, 20.0, 20.0], "Fermer la session", SCREEN, false)[0], 8.0);
    let [x, _, w, _] = tooltip([980.0, 10.0, 20.0, 20.0], "Fermer la session", SCREEN, false);
    assert_eq!(x + w, 992.0);
}

/// a tooltip wider than the window starts at its margin
#[test]
fn a_tooltip_wider_than_the_window_starts_at_its_margin() {
    let long = "Autoriser toujours cette commande dans cette session et dans toutes celles du même dossier";
    let [x, _, w, _] = tooltip([50.0, 10.0, 20.0, 20.0], long, (200.0, 800.0), false);
    assert!(x == 8.0 && x + w <= 192.0, "its words go to the next line: {x} {w}");
}

/// with room on neither side, a tooltip takes the roomier one and stays inside the window
#[test]
fn with_room_on_neither_side_a_tooltip_stays_inside_the_window() {
    let tall = "Une ligne parmi d’autres\n".repeat(26);
    for top in [380.0, 420.0] {
        let [_, y, _, h] = tooltip([400.0, top, 40.0, 30.0], tall.trim_end(), SCREEN, false);
        assert!(h > 400.0 && y >= 8.0 && y + h <= 792.0, "{y} {h}");
    }
}

/// beside a rail button, a tooltip sits on its right, centred on it, inside the window
#[test]
fn beside_a_rail_button_a_tooltip_sits_on_its_right_inside_the_window() {
    let [x, y, _, h] = tooltip([8.0, 100.0, 36.0, 36.0], "Sessions", SCREEN, true);
    assert!(x == 50.0 && (y + h / 2.0 - 118.0).abs() <= 0.5, "{x} {y} {h}");
    assert_eq!(tooltip([8.0, 0.0, 36.0, 10.0], "Sessions", SCREEN, true)[1], 8.0);
}

#[test]
fn a_tooltip_shows_for_the_keyboard_and_goes_with_escape() {
    let mut bench = Bench::of(Desk::default(), |desk, cx| {
        dress(&desk.theme, cx);
        page([crate::kit::icon_button("close", "Fermer", crate::icons::close()).build(&desk.theme)])
    });
    bench.key(Key::Tab);
    bench.wait(0.4);
    assert_eq!(bench.rt.help_tooltip().map(|(words, _)| words), Some("Fermer"));
    bench.key(Key::Escape);
    bench.wait(0.4);
    assert!(bench.rt.help_tooltip().is_none());
}

fn two_dialogs(desk: &Desk, cx: &mut Cx<Desk>) -> El {
    let window = cx.window_size();
    let first = Dialog::new("first", "First").on_close(|desk: &mut Desk, _: &mut Tx| desk.pressed.push("first closed"));
    let ask = Button::new("ask", "Ask").on_press(|desk: &mut Desk, _: &mut Tx| desk.open = true).build(&desk.theme);
    let first = first.child(ask).build(&desk.theme, window);
    let page = col().w_full().h_full().child(over(first, []).absolute(0.0, 0.0).w_full().h_full());
    let yes = Button::new("yes", "Yes").on_press(|desk: &mut Desk, _: &mut Tx| desk.pressed.push("yes")).build(&desk.theme).autofocus();
    let second = desk.open.then(|| Dialog::new("second", "Second?").question().actions([yes]).on_close(|desk: &mut Desk, _: &mut Tx| desk.open = false).build(&desk.theme, window));
    page.children(second)
}

#[test]
fn a_question_over_a_dialog_has_the_keyboard_and_closes_alone() {
    let mut bench = Bench::of(Desk::default(), two_dialogs);
    bench.click("ask");
    bench.key(Key::Enter);
    assert_eq!(bench.rt.state.pressed, ["yes"]);
    bench.key(Key::Escape);
    assert!(!bench.rt.state.open);
    assert_eq!(bench.rt.state.pressed, ["yes"]);
}
