use super::{Bench, Desk, page};
use crate::icons;
use crate::kit::frames::{Column, PageHead, PanelFrame, ResizeHandle, Setting, Tab, card, empty, table, tabs, view_bar};
use crate::kit::{Button, icon_button, switch};
use rune::{Cx, El, Key, col, row, text};

#[test]
fn a_page_head_goes_back_acts_and_closes_and_its_cross_stays_on_its_line() {
    let mut bench = Bench::sized(Desk::default(), (460.0, 300.0), |desk, _| {
        let head = PageHead::new("head", "Un pipeline au nom vraiment très long qui ne tient pas", icons::pipeline())
            .intro("Ce qu’il fait, en une phrase qui passe à la ligne quand il le faut")
            .back(|desk: &mut Desk| desk.pressed.push("back"))
            .child(Button::new("copy", "Dupliquer").build(&desk.theme))
            .close(|desk: &mut Desk| desk.pressed.push("close"));
        col().w_full().child(head.build(&desk.theme))
    });
    bench.click("head-back");
    bench.click("head-close");
    assert_eq!(bench.rt.state.pressed, ["back", "close"]);
    let [[x, y, w, _], [_, other, _, _]] = ["head-close", "copy"].map(|key| bench.element(key).rect);
    assert!(x + w <= 460.0 && y == other);
    bench.heard("heading", "Un pipeline au nom vraiment très long qui ne tient pas");
}

#[test]
fn a_panel_goes_back_refreshes_and_scrolls_under_its_head() {
    let mut bench = Bench::sized(Desk::default(), (400.0, 300.0), |desk, _| {
        let lines = col().children((0..80).map(|line| text(format!("Ligne {line}"))));
        PanelFrame::new("panel", "Contexte", "12 fichiers")
            .back(|desk: &mut Desk| desk.pressed.push("back"))
            .refresh(|desk: &mut Desk| desk.pressed.push("refresh"))
            .foot(Button::new("send", "Envoyer").build(&desk.theme))
            .build(lines, &desk.theme)
    });
    bench.click("panel-back");
    bench.click("panel-refresh");
    assert_eq!(bench.rt.state.pressed, ["back", "refresh"]);
    let [_, y, _, h] = bench.element("send").rect;
    assert!(y + h <= 300.0, "its foot stays in sight");
    bench.heard("region", "Contexte");
}

/// The control stays on the line of its title, whatever the words; a wide one goes under them.
#[test]
fn a_setting_keeps_its_control_in_sight_of_long_words() {
    let bench = Bench::sized(Desk::default(), (420.0, 400.0), |desk, _| {
        let words = "Continuer toute seule après une limite d’usage, sans rien demander";
        let short = Setting::new("one", words)
            .hint("Une explication plus longue encore, qui prend autant de lignes qu’il lui en faut.")
            .control(switch("on", words, true).build(&desk.theme));
        let wide = Setting::new("two", "Dossiers").wide().control(Button::new("add", "Ajouter").build(&desk.theme));
        card(&desk.theme).children([short.build(&desk.theme), wide.build(&desk.theme)])
    });
    let [x, _, w, _] = bench.element("on").rect;
    assert!(x + w <= 420.0 - 16.0, "{x}");
    let [_, title, _, height] = bench.element("two-title").rect;
    assert!(bench.element("add").rect[1] >= title + height);
}

fn drawn(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let t = &desk.theme;
    let list = vec![Tab::new("a", "zsh"), Tab::new("b", "npm run dev"), Tab::new("c", "un titre de terminal bien trop long pour un onglet")];
    let list = tabs("shells", "Terminaux", list, Some(desk.chosen))
        .on_choose(|desk: &mut Desk, at, _| desk.chosen = at)
        .on_close(|desk: &mut Desk, at, _| desk.pressed.push(["a", "b", "c"][at]))
        .build(t);
    page([row().w(400.0).child(list)])
}

#[test]
fn tabs_are_chosen_and_closed_by_the_mouse_and_the_keyboard() {
    let mut bench = Bench::of(Desk::default(), drawn);
    bench.click("shells-b");
    assert_eq!(bench.rt.state.chosen, 1);
    bench.key(Key::Right);
    assert_eq!(bench.rt.state.chosen, 2);
    bench.key(Key::Delete);
    bench.click("shells-a-close");
    assert_eq!((bench.rt.state.pressed.as_slice(), bench.rt.state.chosen), (["c", "a"].as_slice(), 2), "a cross closes and does not choose");
    let [x, _, w, _] = bench.element("shells-c").rect;
    assert!(x + w <= 440.0);
}

#[test]
fn a_table_says_its_rows_and_columns() {
    let bench = Bench::of(Desk::default(), |desk, _| {
        let cells = |name: &str, state: &str| vec![text(name.to_owned()), text(state.to_owned())];
        page([table("keys", "Clés", &[Column::wide("Nom"), Column::of("État", 120.0)], vec![cells("GITHUB_TOKEN", "là"), cells("OPENAI_API_KEY", "manque")], &desk.theme)])
    });
    let heard = bench.heard("table", "Clés").to_string();
    for words in ["Nom", "État", "GITHUB_TOKEN", "manque"] {
        assert!(heard.contains(words), "{words}: {heard}");
    }
    assert_eq!(heard.matches("\"role\":\"row\"").count(), 3);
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
