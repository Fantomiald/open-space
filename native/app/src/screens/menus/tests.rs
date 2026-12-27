use std::rc::Rc;

use rune::{Env, Key, KeyEvent, Mods, NativeView, Runtime};
use snowkite_core::net::link::News;

use super::{Anchor, Beside, Item, MenuItems, Menus, context_menu, context_menu_beside, kit};
use crate::Snowkite;
use crate::testing::nowhere;

fn items() -> MenuItems {
    MenuItems::new("Actions")
        .item(Item::new("Alpha").key("alpha").on_select(|app: &mut Snowkite, tx| {
            app.act(tx, |desk| desk.set_project("/alpha"));
        }))
        .item(Item::new("Beta").key("beta").on_select(|app: &mut Snowkite, tx| {
            app.act(tx, |desk| desk.set_project("/beta"));
        }))
        .item(Item::new("More").key("more").submenu(vec![Item::new("Child").key("child").on_select(|app: &mut Snowkite, tx| {
            app.act(tx, |desk| desk.set_project("/child"));
        })]))
}

fn body(_: &Snowkite, _: &mut rune::Cx<Snowkite>) -> rune::El {
    rune::col().w_full().h_full().child(context_menu("actions", rune::el().key("area").w_full().h_full().focusable(true), |_| items()))
}

fn view(app: &Snowkite, cx: &mut rune::Cx<Snowkite>) -> rune::El {
    crate::frame(body, app, cx)
}

fn window(size: (f32, f32)) -> Runtime<Snowkite> {
    let (outbox, news) = nowhere();
    let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn key(rt: &mut Runtime<Snowkite>, key: Key) {
    let event = KeyEvent { key, mods: Mods::default() };
    rt.key(event.clone());
    rt.update(|app, tx| {
        crate::key(app, &event, tx);
        crate::poll(app, 1.0, tx);
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn open(rt: &mut Runtime<Snowkite>, x: f32, y: f32) {
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

#[test]
fn arrows_typeahead_and_enter_choose_an_item() {
    let mut rt = window((400.0, 300.0));
    open(&mut rt, 20.0, 20.0);
    assert!(rt.presented("actions-menu").is_some());
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Text("b".into()));
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.state.desk.ui().project, "/beta");
}

#[test]
fn arrows_wrap_at_both_ends() {
    let mut rt = window((400.0, 300.0));
    open(&mut rt, 20.0, 20.0);
    key(&mut rt, Key::Up);
    assert_eq!(rt.presented_focus_key(), Some("more"));
    key(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("alpha"));
}

#[test]
fn escape_closes_without_choosing() {
    let mut rt = window((400.0, 300.0));
    open(&mut rt, 20.0, 20.0);
    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.state.desk.ui().project, "");
    assert!(!rt.state.menus.is_open());
}

#[test]
fn a_submenu_opens_under_a_resting_pointer_and_chooses_its_child() {
    let mut rt = window((500.0, 350.0));
    open(&mut rt, 20.0, 20.0);
    let row = rt.presented("more").expect("the submenu row").0;
    rt.pointer_move(row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("more-sub-menu").is_some());
    rt.click("child");
    assert_eq!(rt.state.state.desk.ui().project, "/child");
}

#[test]
fn a_menu_at_the_edge_stays_inside_the_window() {
    let mut rt = window((400.0, 300.0));
    open(&mut rt, 395.0, 295.0);
    let rect = rt.presented("actions-menu").expect("the open menu").0;
    assert!(rect[0] >= 0.0 && rect[1] >= 0.0, "{rect:?}");
    assert!(rect[0] + rect[2] <= 400.5 && rect[1] + rect[3] <= 300.5, "{rect:?}");
}

thread_local! {
    static PAGE: NativeView = NativeView::default();
}

fn mod_body(_: &Snowkite, _: &mut rune::Cx<Snowkite>) -> rune::El {
    PAGE.with(|page| rune::el().key("mod-page").w_full().h_full().native_view(page))
}

fn mod_view(app: &Snowkite, cx: &mut rune::Cx<Snowkite>) -> rune::El {
    crate::frame(mod_body, app, cx)
}

fn mod_window() -> Runtime<Snowkite> {
    let (outbox, news) = nowhere();
    let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), mod_view, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|app, tx| Menus::show(app, "actions".into(), Anchor::At(180.0, 80.0), Rc::new(|_| items()), tx, false));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt
}

#[test]
fn a_menu_is_cut_out_of_a_mod_page_without_covering_the_rest() {
    let rt = mod_window();
    let [x, y, w, h] = rt.presented("actions-menu").expect("the menu").0;
    assert_eq!(rt.native_views().len(), 1);
    let holes = &rt.native_views()[0].occluders;
    let covers = |hole: [f32; 4]| hole[0] <= x + 0.5 && hole[1] <= y + 0.5 && hole[0] + hole[2] >= x + w - 0.5 && hole[1] + hole[3] >= y + h - 0.5;
    assert!(holes.iter().any(|hole| covers(hole.rect)), "the menu is not cut out: {holes:?}");
    assert!(holes.iter().all(|hole| hole.rect[3] < 300.0), "the rest of the page stays visible: {holes:?}");
}

#[test]
fn a_press_in_a_mod_page_closes_the_menu() {
    let mut rt = mod_window();
    assert!(rt.state.menus.is_open());
    rt.update(|app, tx| app.hear(News::Other(r#"{"openSpace":"pressed"}"#.into()), tx));
    assert!(!rt.state.menus.is_open());
}

#[test]
fn menu_surfaces_use_the_page_shadow_and_radius() {
    let theme = crate::theme::Theme::default();
    let kit = kit(&theme);
    assert_eq!(kit.elevation.floating, theme.menu);
    assert_eq!(kit.radius.md, crate::theme::sizes::RADIUS_LG);
    assert_eq!(kit.motion.overlay.duration, crate::theme::sizes::DURATION);
}

#[test]
fn tab_closes_and_returns_focus_to_the_context_area() {
    let mut rt = window((400.0, 300.0));
    open(&mut rt, 20.0, 20.0);
    key(&mut rt, Key::Tab);
    assert!(!rt.state.menus.is_open());
    assert_eq!(rt.presented_focus_key(), Some("actions"));
}

#[test]
fn shift_f10_opens_the_focused_context_area() {
    let mut rt = window((400.0, 300.0));
    rt.update(|_, tx| tx.focus("actions", true));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(rt.state.menus.is_open());
}

fn role_count(rt: &Runtime<Snowkite>, role: &str) -> usize {
    fn walk(node: &serde_json::Value, role: &str, count: &mut usize) {
        if node["role"] == role {
            *count += 1;
        }
        for child in node["children"].as_array().into_iter().flatten() {
            walk(child, role, count);
        }
    }
    let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("an accessibility tree");
    let mut count = 0;
    walk(&tree, role, &mut count);
    count
}

#[test]
fn a_danger_row_insides_a_submenu_has_its_separator() {
    let mut rt = window((500.0, 350.0));
    rt.update(|app, tx| {
        Menus::show(
            app,
            "actions".into(),
            Anchor::At(20.0, 20.0),
            Rc::new(|_| {
                MenuItems::new("Actions").item(Item::new("More").key("more").submenu(vec![Item::new("Child").key("child"), Item::new("Delete").key("delete").danger(true)]))
            }),
            tx,
            false,
        );
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    let row = rt.presented("more").expect("the submenu row").0;
    rt.pointer_move(row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("more-sub-menu").is_some(), "the submenu did not open");
    assert_eq!(role_count(&rt, "splitter"), 1);
}

#[test]
fn what_ends_a_row_is_at_the_edge_of_the_menu_which_keeps_its_width() {
    let mut rt = window((700.0, 400.0));
    let rows = |_: &Snowkite| {
        MenuItems::new("Actions")
            .item(Item::new("A name far longer than the least width of this menu").key("long").shortcut("F"))
            .item(Item::new("On").key("on").checked(true))
            .item(Item::new("More").key("more").submenu(vec![Item::new("One").key("one").radio(true), Item::new("Two").key("two").radio(false)]))
    };
    rt.update(|app, tx| Menus::show(app, "actions".into(), Anchor::At(20.0, 20.0), Rc::new(rows), tx, false));
    let mut widths = vec![];
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        widths.push(rt.presented("actions-menu").expect("the menu").0[2]);
    }
    assert!(widths[0] > 240.0 && widths.iter().all(|width| (width - widths[0]).abs() < 0.6), "{widths:?}");
    let ([x, _, w, _], [left, _, across, _]) = (rt.presented("switch").expect("the switch").0, rt.presented("on").expect("its row").0);
    assert!((left + across - 8.0 - x - w).abs() < 0.6, "the switch ends at {}, its row at {}", x + w, left + across);
}

#[test]
fn a_row_is_read_out_by_its_name() {
    let mut rt = window((400.0, 300.0));
    open(&mut rt, 20.0, 20.0);
    let tree = rt.accessibility_json().to_string();
    for name in ["Alpha", "Beta", "More"] {
        assert!(tree.contains(&format!("\"{name}\"")), "{name} is not in {tree}");
    }
}

thread_local! {
    static PICKED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(vec![]) };
}

fn several() -> Vec<Item> {
    ["one", "two"]
        .map(|name| {
            let on = PICKED.with_borrow(|picked| picked.contains(&name));
            Item::new(name).key(name).icon(crate::icons::unread()).many(on).on_select(move |_: &mut Snowkite, _| {
                PICKED.with_borrow_mut(|picked| if on { picked.retain(|each| *each != name) } else { picked.push(name) });
            })
        })
        .into()
}

fn picked() -> Vec<&'static str> {
    PICKED.with_borrow(Vec::clone)
}

#[test]
fn a_choice_of_several_stays_open_until_escape() {
    let mut rt = window((500.0, 350.0));
    let rows = |_: &Snowkite| several().into_iter().fold(MenuItems::new("Actions"), MenuItems::item);
    rt.update(|app, tx| Menus::show(app, "actions".into(), Anchor::At(20.0, 20.0), Rc::new(rows), tx, false));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert_eq!((picked(), rt.state.menus.is_open()), (vec!["one", "two"], true));
    rt.click("one");
    rt.frame(1.0 / 60.0);
    assert_eq!((picked(), rt.state.menus.is_open()), (vec!["two"], true));
    assert_eq!(role_count(&rt, "menu-item-check-box"), 2);
    key(&mut rt, Key::Escape);
    assert!(!rt.state.menus.is_open());
}

#[test]
fn a_submenu_of_several_choices_takes_the_keyboard_and_stays_open() {
    let mut rt = window((500.0, 350.0));
    let rows = |_: &Snowkite| MenuItems::new("Actions").item(Item::new("Pages").key("pages").submenu(several()));
    rt.update(|app, tx| Menus::show(app, "actions".into(), Anchor::At(20.0, 20.0), Rc::new(rows), tx, false));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Right);
    assert_eq!(rt.presented_focus_key(), Some("one"));
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert_eq!(picked(), ["one", "two"]);
    assert!(rt.state.menus.is_open() && rt.presented("pages-sub-menu").is_some());
}

/// Two buttons in an area with a menu of its own, as the rail has.
fn beside_body(_: &Snowkite, _: &mut rune::Cx<Snowkite>) -> rune::El {
    let button = |key: &str| rune::el().key(key.to_owned()).size(40.0, 40.0).focusable(true).role("button").label(key);
    let own = context_menu_beside("first", button("first"), Beside::Always, |_| items());
    let area = rune::col().w(60.0).h_full().pt(20.0).child(own).child(button("second"));
    rune::row().w_full().h_full().child(context_menu_beside("rail", area, Beside::FromKeys, |_| items()))
}

fn beside_view(app: &Snowkite, cx: &mut rune::Cx<Snowkite>) -> rune::El {
    crate::frame(beside_body, app, cx)
}

fn beside_window() -> Runtime<Snowkite> {
    let (outbox, news) = nowhere();
    let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), beside_view, (500.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn menu_key(rt: &mut Runtime<Snowkite>, on: &'static str) {
    rt.update(move |_, tx| tx.focus(on, true));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }
}

fn is_beside(rt: &Runtime<Snowkite>, menu: &str, button: &str) {
    let ([left, top, ..], [x, y, w, _]) = (rt.presented(menu).expect("the menu").0, rt.presented(button).expect("the button").0);
    assert!((left - (x + w + 8.0)).abs() < 1.0 && (top - y).abs() < 1.0, "the menu is at {left}, {top}, the button ends at {}, {y}", x + w);
}

#[test]
fn a_menu_opens_beside_its_button_from_the_keyboard_and_the_pointer() {
    let mut rt = beside_window();
    menu_key(&mut rt, "first");
    is_beside(&rt, "first-menu", "first");
    key(&mut rt, Key::Escape);
    assert_eq!(rt.presented_focus_key(), Some("first"));
    let mut rt = beside_window();
    open(&mut rt, 20.0, 45.0);
    is_beside(&rt, "first-menu", "first");
}

#[test]
fn the_menu_of_an_area_opens_beside_its_focused_button_or_at_the_pointer() {
    let mut rt = beside_window();
    menu_key(&mut rt, "second");
    is_beside(&rt, "rail-menu", "second");
    key(&mut rt, Key::Escape);
    assert_eq!(rt.presented_focus_key(), Some("second"), "the button has the keyboard again");
    let mut rt = beside_window();
    open(&mut rt, 30.0, 200.0);
    let [left, top, ..] = rt.presented("rail-menu").expect("the menu").0;
    assert!((left - 30.0).abs() < 1.0 && (top - 200.0).abs() < 1.0, "{left}, {top}");
}
