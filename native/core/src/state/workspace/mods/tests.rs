use super::*;
use crate::protocol::Mod;

const PAGE: Surface = Surface { width: 1440.0, height: 900.0, top: None };

fn size(width: f64, height: f64) -> Size {
    Size { width, height }
}

fn rect(left: f64, top: f64, width: f64, height: f64) -> Rect {
    Rect { left, top, width, height }
}

fn spot(left: f64, top: f64) -> Point {
    Point { x: left, y: top }
}

fn placed(left: f64, top: f64, size: Option<WindowSize>) -> ModPlacement {
    ModPlacement { left: Some(left), top: Some(top), size, folded: false }
}

/// opens at its own size under the header and clear of the rail, the next ones beside it, then on a new row
#[test]
fn opens_under_the_header_and_clear_of_the_rail() {
    let spots = opening_spots(&[size(380.0, 320.0), size(420.0, 200.0), size(380.0, 300.0), size(380.0, 300.0)], PAGE);
    assert_eq!(spots[..3], [spot(72.0, 72.0), spot(464.0, 72.0), spot(896.0, 72.0)]);
    assert_eq!(spots[3], spot(72.0, 72.0 + 320.0 + MOD_HEAD + 12.0), "below the tallest of the row");
    assert_eq!(mod_box(size(380.0, 320.0), &ModPlacement::default(), spots[0], PAGE, None), rect(72.0, 72.0, 380.0, 320.0 + MOD_HEAD));
    let small = Surface { width: 500.0, height: 400.0, top: None };
    let huge = mod_box(size(960.0, 900.0), &ModPlacement::default(), spot(12.0, 72.0), small, None);
    assert!(huge.width <= 500.0 && huge.height <= 400.0 && huge.left >= 0.0 && huge.top >= 0.0);
}

/// stays under the header, even taller than the room left under it or with the header on several lines
#[test]
fn stays_under_the_header() {
    let short = Surface { width: 1280.0, height: 800.0, top: Some(64.0) };
    let tall = mod_box(size(420.0, 880.0), &ModPlacement::default(), spot(12.0, 72.0), short, None);
    assert_eq!(tall.top, 64.0, "right under the header, not over it");
    assert!(tall.top + tall.height <= short.height - 12.0, "shorter instead, its foot in the page");
    let wrapped = Surface { width: 900.0, height: 800.0, top: Some(160.0) };
    assert_eq!(opening_spots(&[size(380.0, 320.0)], wrapped)[0].y, 160.0);
    assert_eq!(mod_box(size(380.0, 320.0), &placed(40.0, 20.0, None), spot(12.0, 72.0), wrapped, None).top, 160.0);
    assert_eq!(resize_mod(rect(40.0, 200.0, 380.0, 356.0), Edge::N, 0.0, -150.0, wrapped, None).top, 160.0);
}

/// stays where the user left it, at the size they gave it
#[test]
fn stays_where_the_user_left_it() {
    let placement = placed(600.0, 300.0, Some(WindowSize { width: 500.0, height: 200.0 }));
    assert_eq!(mod_box(size(380.0, 320.0), &placement, spot(12.0, 72.0), PAGE, None), rect(600.0, 300.0, 500.0, 200.0 + MOD_HEAD));
}

/// is never taller than its content, even at the size the user gave it or pulled to
#[test]
fn is_never_taller_than_its_content() {
    let placement = placed(600.0, 300.0, Some(WindowSize { width: 500.0, height: 400.0 }));
    let height = |placement: &ModPlacement, content| mod_box(size(380.0, 320.0), placement, spot(12.0, 72.0), PAGE, Some(content)).height;
    assert_eq!(height(&ModPlacement::default(), 180.0), 180.0 + MOD_HEAD);
    assert_eq!(height(&placement, 250.0), 250.0 + MOD_HEAD);
    assert_eq!(height(&ModPlacement::default(), 60.0), 60.0 + MOD_HEAD, "below the smallest size");
    assert_eq!(resize_mod(rect(100.0, 100.0, 400.0, 300.0), Edge::S, 0.0, 200.0, PAGE, Some(280.0)).height, 280.0 + MOD_HEAD);
}

/// is resized from any side, the opposite one staying, never below its smallest size
#[test]
fn is_resized_from_any_side() {
    let start = rect(100.0, 100.0, 400.0, 300.0);
    assert_eq!(resize_mod(start, Edge::Se, 50.0, 40.0, PAGE, None), rect(100.0, 100.0, 450.0, 340.0));
    let from_left = resize_mod(start, Edge::W, -60.0, 0.0, PAGE, None);
    assert_eq!(from_left.left + from_left.width, 500.0, "its right side stays");
    let tiny = resize_mod(start, Edge::Nw, 1000.0, 1000.0, PAGE, None);
    assert!(tiny.width >= 240.0 && tiny.height >= 120.0 + MOD_HEAD);
    assert_eq!((tiny.left + tiny.width, tiny.top + tiny.height), (500.0, 400.0));
}

#[test]
fn a_placement_is_kept_as_the_page_keeps_it() {
    let kept = r#"{"left":10,"top":null,"size":{"width":300,"height":200},"folded":true}"#;
    let read: ModPlacement = serde_json::from_str(kept).unwrap();
    assert_eq!(read, ModPlacement { left: Some(10.0), top: None, size: Some(WindowSize { width: 300.0, height: 200.0 }), folded: true });
    let written = serde_json::to_value(&read).unwrap();
    assert_eq!(written["size"]["height"], 200.0);
    assert_eq!(placement_key("notes"), "mod-placement:notes");
    assert_eq!(opening_key("notes"), "mod-opening:notes");
}

#[test]
fn a_mod_opens_as_a_page_until_the_user_chose_otherwise() {
    assert_eq!(mod_opening(None), ModOpening::Page);
    assert_eq!(mod_opening(Some("floating")), ModOpening::Floating);
    assert_eq!(mod_opening(Some("sideways")), ModOpening::Page);
    for how in [ModOpening::Page, ModOpening::Beside, ModOpening::Floating] {
        assert_eq!(mod_opening(Some(how.as_str())), how);
    }
}

#[test]
fn opening_a_mod_does_what_the_page_does() {
    use ModStep::*;
    let id = || "m".to_owned();
    let open = |how, out, placement: ModPlacement| open_as("m", how, out, placement, 380.0, 1440.0);
    assert_eq!(open(ModOpening::Page, false, ModPlacement::default()), [Page(Some(id()))]);
    assert_eq!(open(ModOpening::Beside, false, ModPlacement::default()), [Page(None), Close(id()), Open(id())]);
    assert_eq!(open(ModOpening::Floating, true, ModPlacement::default()), [Page(None), Open(id())], "one in a window of its own is brought forward");
    let floated = |placement| {
        let steps = open(ModOpening::Floating, false, placement);
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[4], Undock(id()));
        match &steps[3] {
            Place(placement) => placement.clone(),
            step => panic!("{step:?}"),
        }
    };
    let new = floated(ModPlacement { folded: true, ..ModPlacement::default() });
    assert_eq!(new, placed(1440.0 - 380.0 - 24.0, 72.0, None));
    let kept = floated(placed(5.0, 6.0, None));
    assert_eq!(kept, placed(5.0, 6.0, None));
    assert_eq!(open_as("m", ModOpening::Floating, false, ModPlacement::default(), 380.0, 300.0)[3], Place(placed(72.0, 72.0, None)));
}

#[test]
fn a_mods_button_shows_it_as_usual_or_puts_it_away() {
    let open = ["m".to_owned()];
    assert!(is_mod_shown(&open, None, "m"));
    assert!(!is_mod_shown(&open, Some("other"), "m"), "a page lies over the floating ones");
    assert!(is_mod_shown(&[], Some("m"), "m"));
    assert_eq!(toggle_mod(&[], Some("m"), "m"), Some(ModStep::Page(None)));
    assert_eq!(toggle_mod(&open, None, "m"), Some(ModStep::Close("m".into())));
    assert_eq!(toggle_mod(&[], None, "m"), None, "to be opened as usual");
}

#[test]
fn a_mod_has_news_until_it_is_open() {
    let news = [Mod { id: "m".into(), unread: true, ..Mod::default() }, Mod { id: "n".into(), ..Mod::default() }];
    assert!(mods_news(&news, &[]));
    assert!(!mods_news(&news, &["m".to_owned()]));
    assert!(!mods_news(&[], &[]));
}
