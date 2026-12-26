use super::{Bench, Desk, page};
use crate::kit::{Field, NumberField, typed_number};
use rune::{Cx, El, Key, Mods, row};

fn view(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let t = &desk.theme;
    let name = Field::new("name", "Prénom", &desk.name)
        .placeholder("Camille")
        .disabled(desk.off)
        .error(desk.name.text.starts_with(' ').then_some("Pas d’espace au début"))
        .on_edit(|desk: &mut Desk| &mut desk.name)
        .on_change(|desk: &mut Desk, _| desk.pressed.push("change"))
        .on_submit(|desk: &mut Desk, _| desk.pressed.push("submit"));
    let note = Field::new("note", "Consigne", &desk.note).rows(3, 6).on_edit(|desk: &mut Desk| &mut desk.note);
    let limit = NumberField::new("limit", "Sessions", &desk.typed, desk.limit, 3..=40, 12)
        .disabled(desk.off)
        .on_change(|desk: &mut Desk| &mut desk.typed, |desk: &mut Desk, value, _| desk.limit = value);
    page([name.build(t), note.build(t), limit.build(t)])
}

#[test]
fn a_field_takes_what_is_typed_and_enter_sends_it() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("name");
    bench.types("Zoé");
    bench.key(Key::Enter);
    assert_eq!(bench.rt.state.name.text, "Zoé");
    assert_eq!(bench.rt.state.pressed, ["change", "change", "change", "submit"]);
    let heard = bench.heard("text-input", "Prénom");
    assert_eq!(heard["value"], "Zoé", "{heard}");
}

/// The whole box is the field, its edge included.
#[test]
fn a_click_on_the_edge_of_a_field_gives_it_the_keyboard() {
    let mut bench = Bench::of(Desk::default(), view);
    let [x, y, w, h] = bench.element("name-box").rect;
    assert_eq!(h, 28.0);
    bench.click_at(x + w - 3.0, y + 3.0);
    assert_eq!(bench.focused().as_deref(), Some("name"));
}

#[test]
fn an_area_keeps_enter_for_a_new_line_grows_and_lets_tab_go() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("note");
    let before = bench.element("note-box").rect[3];
    for _ in 0..4 {
        bench.types("a");
        bench.key(Key::Enter);
    }
    assert_eq!(bench.rt.state.note.text, "a\na\na\na\n");
    assert!(bench.element("note-box").rect[3] > before + 20.0);
    bench.key(Key::Tab);
    assert_eq!(bench.focused().as_deref(), Some("limit"));
    bench.with(Key::Tab, Mods { shift: true, ..Mods::default() });
    assert_eq!(bench.focused().as_deref(), Some("note"));
}

#[test]
fn a_disabled_field_takes_nothing() {
    let mut bench = Bench::of(Desk { off: true, ..Desk::default() }, view);
    bench.click("name");
    bench.types("x");
    bench.click("limit");
    bench.types("9");
    assert_eq!((bench.rt.state.name.text.as_str(), bench.rt.state.limit), ("", None));
}

#[test]
fn what_is_wrong_with_a_field_is_written_under_it_and_read_out() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("name");
    bench.types(" ");
    let heard = bench.heard("text-input", "Prénom");
    assert!(heard.to_string().contains("Pas d’espace au début"), "{heard}");
    assert!(bench.find("name-error").is_some());
}

#[test]
fn a_number_tells_only_what_is_within_bounds_and_keeps_what_is_typed_until_it_is_left() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("limit");
    bench.with(Key::Text("a".into()), Mods { cmd: true, ..Mods::default() });
    bench.types("4");
    assert_eq!((bench.rt.state.typed.text(), bench.rt.state.limit), ("4", Some(4)));
    bench.types("1");
    assert_eq!((bench.rt.state.typed.text(), bench.rt.state.limit), ("41", Some(12)), "too much: back to the default it showed");
    bench.key(Key::Tab);
    assert_eq!(bench.heard("spin-button", "Sessions")["value"], "12");
}

#[test]
fn the_arrows_step_a_number_from_the_default_it_shows_and_stop_at_its_bounds() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("limit");
    bench.key(Key::Up);
    assert_eq!(bench.rt.state.limit, Some(13));
    for _ in 0..30 {
        bench.key(Key::Up);
    }
    assert_eq!(bench.rt.state.limit, Some(40));
    bench.key(Key::Down);
    assert_eq!(bench.rt.state.limit, Some(39));
}

/// The server says another value while nothing is typed: the field shows it.
#[test]
fn a_number_follows_its_value_when_nobody_types() {
    let mut bench = Bench::of(Desk::default(), view);
    bench.click("limit");
    bench.types("0");
    bench.key(Key::Tab);
    bench.rt.update(|desk, _| desk.limit = Some(7));
    bench.draw();
    assert_eq!(bench.heard("spin-button", "Sessions")["value"], "7");
}

fn kept(text: &str, before: Option<u64>, current: Option<u64>) -> Option<u64> {
    typed_number(text, &(3..=40), 12, before, current)
}

/// is the number typed when it is a whole one within bounds
#[test]
fn is_the_number_typed_when_it_is_a_whole_one_within_bounds() {
    assert_eq!(["3", "20", "40"].map(|text| kept(text, Some(12), Some(12))), [Some(3), Some(20), Some(40)]);
}

/// is the value before the typing for anything else, so the 4 of 41 is taken back
#[test]
fn is_the_value_before_the_typing_for_anything_else() {
    for text in ["", "2", "41", "3.5", "-5", "+5", "1e1", "x", "99999999999999999999999"] {
        assert_eq!(kept(text, Some(20), Some(4)), Some(20), "{text}");
    }
}

/// stays absent when nothing was set and nothing was kept meanwhile, else goes back to the default
#[test]
fn stays_absent_when_nothing_was_set_else_goes_back_to_the_default() {
    assert_eq!(kept("2", None, None), None);
    assert_eq!(kept("41", None, Some(4)), Some(12));
}

#[test]
fn a_field_gives_way_in_a_narrow_row() {
    let bench = Bench::sized(Desk::default(), (180.0, 200.0), |desk, _| {
        page([row().w_full().child(Field::new("name", "Prénom", &desk.name).placeholder("Une très longue indication qui ne tient pas").build(&desk.theme))])
    });
    let [x, _, w, _] = bench.element("name-box").rect;
    assert!(x + w <= 140.0, "{x} {w}");
}
