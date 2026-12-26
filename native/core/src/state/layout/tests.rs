//! The cases of the page's tests about where windows sit, each under its title.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::below::*;
use super::boxes::*;
use super::docking::*;
use super::out::*;
use super::picture_ratio::*;
use super::pip::*;
use super::room_frame::*;
use super::stack::*;
use super::windows::*;
use super::*;
use crate::protocol::{BrowserFormat, BrowserState, BrowserTab};
use crate::state::Effects;

fn grid(columns: &[&[&str]]) -> Vec<Vec<String>> {
    columns.iter().map(|column| column.iter().map(|id| id.to_string()).collect()).collect()
}

fn rect(left: f64, top: f64, width: f64, height: f64) -> Rect {
    Rect { left, top, width, height }
}

fn size(width: f64, height: f64) -> Size {
    Size { width, height }
}

fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

fn boxes(boxes: &[(&str, Rect)]) -> BTreeMap<String, Rect> {
    boxes.iter().map(|(id, rect)| (id.to_string(), *rect)).collect()
}

fn free(floating: &[(&str, Rect)], order: &[&str]) -> FreeLayout {
    FreeLayout { boxes: boxes(floating), order: order.iter().map(|id| id.to_string()).collect() }
}

fn column(column: usize, row: usize) -> Option<DropSlot> {
    Some(DropSlot { column, row, side: None })
}

fn beside(column: usize, row: usize, side: Beside) -> Option<DropSlot> {
    Some(DropSlot { column, row, side: Some(side) })
}

fn moved(columns: &[&[&str]], id: &str, to: Option<DropSlot>, max: usize, tiling: Tiling) -> Vec<Vec<String>> {
    move_in(&grid(columns), id, to.unwrap(), max, tiling)
}

mod sessions_side_by_side {
    use super::*;

    fn add(columns: &[Vec<String>], id: &str, max: usize, tiling: Tiling) -> Vec<Vec<String>> {
        add_to(columns, id, max, tiling).unwrap()
    }

    /// fills the right column, then opens a second, then refuses past six
    #[test]
    fn fills_then_refuses() {
        let mut columns = add(&grid(&[&["a"]]), "b", 2, ROOM_TILING);
        columns = add(&columns, "c", 2, ROOM_TILING);
        assert_eq!(columns, grid(&[&["a", "b", "c"]]));
        columns = add(&columns, "d", 2, ROOM_TILING);
        assert_eq!(columns, grid(&[&["a", "b", "c"], &["d"]]));
        columns = add(&add(&columns, "e", 2, ROOM_TILING), "f", 2, ROOM_TILING);
        assert!(is_full(&columns, 2, ROOM_TILING));
        assert_eq!(add_to(&columns, "g", 2, ROOM_TILING), None);
        assert_eq!(add_to(&grid(&[&["a", "b", "c"]]), "d", 1, ROOM_TILING), None, "a window too narrow for a second column");
    }

    /// keeps every window in its column when one closes: only the ones under it move up
    #[test]
    fn closing_moves_up_the_ones_under() {
        assert_eq!(remove_from(&grid(&[&["a", "b", "c"], &["d", "e"]]), "a", ROOM_TILING), grid(&[&["b", "c"], &["d", "e"]]));
        assert_eq!(remove_from(&grid(&[&["a"], &["d", "e"]]), "a", ROOM_TILING), grid(&[&["d", "e"]]), "an empty column goes");
        assert_eq!(add(&grid(&[&["b", "c"], &["d", "e"]]), "x", 2, ROOM_TILING), grid(&[&["b", "c", "x"], &["d", "e"]]), "the hole is filled first");
    }

    /// shows a clicked session in the place of the one in use
    #[test]
    fn replaces_in_place() {
        assert_eq!(replace_in(&grid(&[&["a", "b"], &["c"]]), "b", "x"), grid(&[&["a", "x"], &["c"]]));
    }

    /// gives the keyboard to the window under the one closed, else above, else the other column
    #[test]
    fn next_focus_goes_under_above_or_across() {
        assert_eq!(next_focus(&grid(&[&["a", "b", "c"]]), "b"), Some("c"));
        assert_eq!(next_focus(&grid(&[&["a", "b", "c"]]), "c"), Some("b"));
        assert_eq!(next_focus(&grid(&[&["a"], &["d"]]), "a"), Some("d"));
        assert_eq!(next_focus(&grid(&[&["a"]]), "a"), None);
        assert_eq!(next_focus(&grid(&[&["a"], &["d"]]), "gone"), Some("a"));
    }

    /// places the windows: each column shares its height, a window alone takes all of it
    #[test]
    fn places_the_windows() {
        assert_eq!(placement(&grid(&[&["a", "b"]]), ROOM_TILING).rows, 2);
        let columns = grid(&[&["a", "b", "c"], &["d"]]);
        let placed = placement(&columns, ROOM_TILING);
        assert_eq!(placed.rows, 3);
        assert_eq!(placed.slots.last(), Some(&Slot { id: "d", column: 1, row: 0, span: 3 }));
        assert_eq!(placement(&[], ROOM_TILING).rows, 1);
    }

    /// in focus mode, opens the newest on the left, three columns, then splits the first, the second, the third, and refuses past six
    #[test]
    fn focus_mode_opens_the_newest_on_the_left() {
        let mut columns = vec![];
        for id in ["a", "b", "c"] {
            columns = add(&columns, id, 3, FOCUS_TILING);
        }
        assert_eq!(columns, grid(&[&["c"], &["b"], &["a"]]));
        columns = add(&columns, "d", 3, FOCUS_TILING);
        assert_eq!(columns, grid(&[&["d", "c"], &["b"], &["a"]]));
        columns = add(&columns, "e", 3, FOCUS_TILING);
        assert_eq!(columns, grid(&[&["e", "d"], &["c", "b"], &["a"]]));
        columns = add(&columns, "f", 3, FOCUS_TILING);
        assert_eq!(columns, grid(&[&["f", "e"], &["d", "c"], &["b", "a"]]));
        assert_eq!(add(&grid(&[&["c"], &["b", "x"], &["a"]]), "d", 3, FOCUS_TILING), grid(&[&["d", "c"], &["b", "x"], &["a"]]), "a shape set by hand is kept");
        assert!(is_full(&columns, 3, FOCUS_TILING));
        assert_eq!(add_to(&columns, "g", 3, FOCUS_TILING), None);
    }

    /// in focus mode, keeps the columns when one closes or is replaced, and fills a column that went
    #[test]
    fn focus_mode_fills_a_column_that_went() {
        assert_eq!(remove_from(&grid(&[&["e", "d"], &["c", "b"], &["a"]]), "e", FOCUS_TILING), grid(&[&["d"], &["c", "b"], &["a"]]));
        assert_eq!(remove_from(&grid(&[&["d", "c"], &["b"], &["a"]]), "b", FOCUS_TILING), grid(&[&["d"], &["c"], &["a"]]));
        assert_eq!(remove_from(&grid(&[&["b"], &["a"]]), "b", FOCUS_TILING), grid(&[&["a"]]));
        assert_eq!(replace_in(&grid(&[&["f", "e"], &["d", "c"], &["b", "a"]]), "c", "x"), grid(&[&["f", "e"], &["d", "x"], &["b", "a"]]));
        assert_eq!(fit_columns(&grid(&[&["e", "d"], &["c", "b"], &["a"]]), 2, FOCUS_TILING), grid(&[&["e", "d"], &["c", "b"]]), "the oldest close");
        assert_eq!(fit_columns(&grid(&[&["c", "b"], &["a"]]), 3, FOCUS_TILING), grid(&[&["c"], &["b"], &["a"]]), "a wider window spreads them out");
        assert_eq!(fit_columns(&[], 3, FOCUS_TILING), grid(&[]));
    }

    /// in focus mode, starts from the left and lets a window alone in its column take its height
    #[test]
    fn focus_mode_starts_from_the_left() {
        let columns = grid(&[&["d", "c"], &["b"], &["a"]]);
        let placed = placement(&columns, FOCUS_TILING);
        assert_eq!(placed.rows, 2);
        let slot = |id| placed.slots.iter().find(|slot| slot.id == id);
        assert_eq!(slot("d"), Some(&Slot { id: "d", column: 2, row: 0, span: 1 }), "the first column is the last from the right");
        assert_eq!(slot("b"), Some(&Slot { id: "b", column: 1, row: 0, span: 2 }));
    }

    /// lays the open windows out again when focus mode comes or goes, closing the ones with no room
    #[test]
    fn retiles() {
        assert_eq!(retile(&grid(&[&["a", "b", "c"], &["d"]]), 3, FOCUS_TILING), grid(&[&["d", "c"], &["b"], &["a"]]), "the last opened first");
        assert_eq!(retile(&grid(&[&["d", "c"], &["b"], &["a"]]), 2, ROOM_TILING), grid(&[&["a", "b", "c"], &["d"]]), "and back in the order they were opened");
        assert_eq!(retile(&grid(&[&["f", "e"], &["d", "c"], &["b", "a"]]), 1, ROOM_TILING), grid(&[&["a", "b", "c"]]));
        assert_eq!(max_columns(1440.0, FOCUS_TILING), 3, "three columns beside the list on a laptop");
    }

    /// fits two columns from about 1100px, never more, and closes the one that no longer fits
    #[test]
    fn fits_two_columns() {
        assert_eq!(max_columns(390.0, ROOM_TILING), 1);
        assert_eq!(max_columns(1100.0, ROOM_TILING), 1);
        assert_eq!(max_columns(1280.0, ROOM_TILING), 2);
        assert_eq!(max_columns(3840.0, ROOM_TILING), 2);
        assert_eq!(fit_columns(&grid(&[&["a"], &["b"]]), 1, ROOM_TILING), grid(&[&["a"]]));
    }
}

mod room_frame {
    use super::*;

    const HOME: Rect = Rect { left: 0.0, top: 50.0, width: 800.0, height: 600.0 };
    const BOUNDS: Rect = Rect { left: 0.0, top: 50.0, width: 1400.0, height: 600.0 };

    fn frame(x: f64, y: f64, scale: f64) -> RoomFrame {
        RoomFrame { x, y, scale }
    }

    /// keeps the room inside the bounds
    #[test]
    fn inside_the_bounds() {
        assert_eq!(room_box(HOME, clamp_room(frame(2.0, -1.0, 1.0), HOME, BOUNDS)), rect(600.0, 50.0, 800.0, 600.0));
    }

    /// bounds the scale
    #[test]
    fn bounds_the_scale() {
        assert_eq!(clamp_room(frame(0.0, 0.0, 3.0), HOME, BOUNDS).scale, 1.0);
        assert_eq!(clamp_room(frame(0.0, 0.0, 0.1), HOME, BOUNDS).scale, MIN_ROOM_SCALE);
    }

    /// zooms around the pointer
    #[test]
    fn zooms_around_the_pointer() {
        let room = room_box(HOME, zoom_room(DEFAULT_ROOM_FRAME, HOME, BOUNDS, at(400.0, 350.0), 0.75));
        assert_eq!([room.left + room.width / 2.0, room.top + room.height / 2.0, room.width], [400.0, 350.0, 600.0]);
    }

    /// pans and stops at the edge
    #[test]
    fn pans_to_the_edge() {
        assert_eq!(room_box(HOME, pan_room(DEFAULT_ROOM_FRAME, HOME, BOUNDS, 900.0, 0.0)).left, 600.0);
    }

    /// a smaller window brings a saved room back in view
    #[test]
    fn a_smaller_window() {
        let small = rect(0.0, 50.0, 900.0, 600.0);
        assert_eq!(room_box(HOME, clamp_room(frame(0.75, 0.0, 1.0), HOME, small)).left, 100.0);
    }

    /// drops saved frames that are not numbers
    #[test]
    fn drops_broken_frames() {
        assert_eq!(
            sanitize_room_frames(&json!({ "office": { "x": 0.1, "y": 0, "scale": 0.5 }, "lounge": { "x": "a" } })),
            BTreeMap::from([(RoomName::Office, frame(0.1, 0.0, 0.5))])
        );
        assert_eq!(sanitize_room_frames(&json!({ "automata": { "x": 0, "y": 0.2, "scale": 0.8 } })), BTreeMap::from([(RoomName::Automata, frame(0.0, 0.2, 0.8))]));
        assert_eq!(sanitize_room_frames(&Value::Null), BTreeMap::new());
        assert_eq!(
            serde_json::to_value(sanitize_room_frames(&json!({ "lounge": { "x": 0, "y": 0, "scale": 1 } }))).unwrap(),
            json!({ "lounge": { "x": 0.0, "y": 0.0, "scale": 1.0 } })
        );
    }
}

mod drag_threshold {
    use super::*;

    /// a small slip is still a click
    #[test]
    fn a_slip() {
        assert!(!starts_drag(at(0.0, 0.0), at(3.0, 2.0)));
    }

    /// past four pixels it is a drag
    #[test]
    fn a_drag() {
        assert!(starts_drag(at(0.0, 0.0), at(4.0, 3.0)));
    }
}

mod moving_in_the_grid {
    use super::*;

    /// moves into another column
    #[test]
    fn into_another_column() {
        assert_eq!(moved(&[&["a", "b"], &["c"]], "b", column(1, 0), 2, ROOM_TILING), grid(&[&["a"], &["b", "c"]]));
    }

    /// swaps with a full column
    #[test]
    fn swaps_with_a_full_column() {
        assert_eq!(moved(&[&["a", "b", "c"], &["d"]], "d", column(0, 1), 2, ROOM_TILING), grid(&[&["a", "d", "c"], &["b"]]));
    }

    /// opens a new column when there is room
    #[test]
    fn opens_a_new_column() {
        assert_eq!(moved(&[&["a", "b"]], "b", column(1, 0), 2, ROOM_TILING), grid(&[&["a"], &["b"]]));
    }

    /// stays in its column when no other column fits
    #[test]
    fn stays_when_none_fits() {
        assert_eq!(moved(&[&["a", "b"], &["c"]], "b", column(2, 0), 2, ROOM_TILING), grid(&[&["a", "b"], &["c"]]));
    }

    /// moves down its own column
    #[test]
    fn down_its_own_column() {
        assert_eq!(moved(&[&["a", "b", "c"]], "a", column(0, 3), 2, ROOM_TILING), grid(&[&["b", "c", "a"]]));
    }

    /// in focus mode, takes the place of the window it was dropped on, rightwards too
    #[test]
    fn takes_the_place_in_focus_mode() {
        assert_eq!(moved(&[&["a", "b"], &["c"], &["d"]], "a", column(2, 0), 3, FOCUS_TILING), grid(&[&["b"], &["c"], &["a", "d"]]));
        assert_eq!(moved(&[&["a", "b"], &["c"], &["d"]], "d", column(0, 0), 3, FOCUS_TILING), grid(&[&["d", "b"], &["c"], &["a"]]));
    }

    /// takes a column of its own on the side of a column
    #[test]
    fn a_column_of_its_own() {
        assert_eq!(moved(&[&["a", "b"], &["c"], &["d"]], "c", beside(0, 0, Beside::Before), 3, FOCUS_TILING), grid(&[&["c"], &["a", "b"], &["d"]]));
        assert_eq!(moved(&[&["a", "b"], &["c"]], "a", beside(1, 0, Beside::After), 3, FOCUS_TILING), grid(&[&["b"], &["c"], &["a"]]));
    }

    /// joins the column instead when no other column fits
    #[test]
    fn joins_the_column_instead() {
        assert_eq!(moved(&[&["a", "b"], &["c"], &["d"]], "a", beside(2, 1, Beside::After), 3, FOCUS_TILING), grid(&[&["b"], &["c"], &["d", "a"]]));
    }

    /// ignores a session that left
    #[test]
    fn ignores_one_that_left() {
        assert_eq!(moved(&[&["a"]], "z", column(0, 0), 2, ROOM_TILING), grid(&[&["a"]]));
    }
}

mod where_a_dragged_window_lands {
    use super::*;

    fn drop(x: f64, y: f64) -> Option<DropSlot> {
        let slots = [
            Placed { id: "a", column: 0, row: 0, rect: rect(506.0, 0.0, 494.0, 192.0) },
            Placed { id: "b", column: 1, row: 0, rect: rect(0.0, 0.0, 494.0, 192.0) },
            Placed { id: "c", column: 1, row: 1, rect: rect(0.0, 204.0, 494.0, 192.0) },
        ];
        drop_at(&slots, at(x, y), 2, ROOM_TILING)
    }

    /// the lower half of a window is after it
    #[test]
    fn lower_half() {
        assert_eq!(drop(700.0, 150.0), column(0, 1));
    }

    /// the upper half of a window is before it
    #[test]
    fn upper_half() {
        assert_eq!(drop(100.0, 50.0), column(1, 0));
    }

    /// beyond the last column is a new one
    #[test]
    fn beyond_the_last_column() {
        assert_eq!(drop(-50.0, 50.0), column(2, 0));
    }

    /// near the side of a column is a column of its own
    #[test]
    fn near_the_side() {
        assert_eq!(drop(20.0, 50.0), beside(1, 0, Beside::After));
        assert_eq!(drop(980.0, 150.0), beside(0, 1, Beside::Before));
    }

    /// the other side is nowhere
    #[test]
    fn the_other_side() {
        assert_eq!(drop(1100.0, 50.0), None);
        assert_eq!(drop_at(&[], at(0.0, 0.0), 0, ROOM_TILING), None);
    }
}

mod the_grid_as_boxes {
    use super::*;

    fn boxes_of(columns: &[&[&str]], sizes: Option<&GridSizes>, area: Size, tiling: Tiling) -> BTreeMap<String, Rect> {
        grid_boxes(&grid(columns), sizes, area, tiling, GAP)
    }

    const AREA: Size = Size { width: 1000.0, height: 600.0 };

    /// lays the room out from the right, each column sharing its height
    #[test]
    fn from_the_right() {
        let laid = boxes_of(&[&["a"], &["b", "c"]], None, AREA, ROOM_TILING);
        assert_eq!(laid["a"], rect(506.0, 0.0, 494.0, 600.0));
        assert_eq!(laid["c"], rect(0.0, 306.0, 494.0, 294.0));
    }

    /// two windows in two columns are both whole
    #[test]
    fn both_whole() {
        let laid = boxes_of(&[&["a"], &["b"]], None, AREA, ROOM_TILING);
        assert_eq!(laid["a"].height, 600.0);
        assert_eq!(laid["b"].height, 600.0);
    }

    /// a window alone in its focus column takes its height
    #[test]
    fn alone_in_a_focus_column() {
        assert_eq!(boxes_of(&[&["a", "b"], &["c"]], None, AREA, FOCUS_TILING)["c"], rect(506.0, 0.0, 494.0, 600.0));
    }

    /// follows the sizes set by hand
    #[test]
    fn follows_sizes() {
        let sizes = GridSizes { columns: vec![0.75, 0.25], rows: vec![vec![1.0], vec![1.0]] };
        assert_eq!(boxes_of(&[&["a"], &["b"]], Some(&sizes), AREA, ROOM_TILING)["a"].width, 741.0);
    }

    /// sizes that no longer fit the grid are dropped
    #[test]
    fn drops_sizes_that_do_not_fit() {
        let sizes = GridSizes { columns: vec![0.5, 0.5], rows: vec![vec![1.0], vec![1.0]] };
        let laid = boxes_of(&[&["a"], &["b"], &["c"]], Some(&sizes), size(1024.0, 600.0), Tiling { max_columns: 3, ..ROOM_TILING });
        assert_eq!(laid["a"].width, 1000.0 / 3.0);
    }
}

mod a_gutter_pulled {
    use super::*;

    /// moves the line between two tracks
    #[test]
    fn moves_the_line() {
        assert_eq!(resize_track(&[0.5, 0.5], 0, 100.0, 1000.0, 320.0), [0.6, 0.4]);
    }

    /// stops at the smallest size
    #[test]
    fn stops_at_the_smallest() {
        assert_eq!(resize_track(&[0.5, 0.5], 0, 400.0, 1000.0, 320.0), [0.68, 0.32]);
    }

    /// A session can close while its gutter is being pulled.
    #[test]
    fn a_line_that_is_gone_moves_nothing() {
        assert_eq!(resize_track(&[1.0], 0, 100.0, 1000.0, 320.0), [1.0]);
        assert_eq!(resize_track(&[0.5, 0.5], 4, 100.0, 1000.0, 320.0), [0.5, 0.5]);
        assert!(heights_of(&grid(&[&["a"]]), None, 3).is_empty());
    }
}

mod sizes_when_the_windows_change {
    use super::*;

    fn sizes(columns: &[f64], rows: &[&[f64]]) -> GridSizes {
        GridSizes { columns: columns.to_vec(), rows: rows.iter().map(|row| row.to_vec()).collect() }
    }

    fn set() -> GridSizes {
        sizes(&[0.6, 0.4], &[&[0.5, 0.3, 0.2], &[0.2, 0.3, 0.5]])
    }

    /// a column that gained a window is shared out again
    #[test]
    fn a_column_that_gained() {
        let kept = keep_sizes(&grid(&[&["a", "b"], &["c"]]), &grid(&[&["a", "b", "d"], &["c"]]), Some(&set()));
        assert_eq!(kept, Some(sizes(&[0.6, 0.4], &[&[], &[0.2, 0.3, 0.5]])));
    }

    /// a new column takes its share, the others keep their proportions but stay readable
    #[test]
    fn a_new_column() {
        let kept = keep_sizes(&grid(&[&["a"], &["b"]]), &grid(&[&["c"], &["a"], &["b"]]), Some(&sizes(&[0.6, 0.4], &[&[1.0], &[1.0]]))).unwrap();
        assert_eq!((kept.columns.iter().sum::<f64>() * 1000.0).round(), 1000.0);
        assert!(kept.columns[1] > kept.columns[2]);
        assert!(kept.columns.iter().all(|&column| column > 0.29));
    }

    /// a column closed gives its room to the others, in proportion
    #[test]
    fn a_column_closed() {
        let before = sizes(&[0.5, 0.25, 0.25], &[&[1.0], &[1.0], &[1.0]]);
        let kept = keep_sizes(&grid(&[&["a"], &["b"], &["c"]]), &grid(&[&["a"], &["b"]]), Some(&before)).unwrap();
        assert_eq!(kept.columns.iter().map(|column| (column * 100.0).round()).collect::<Vec<_>>(), [56.0, 44.0]);
    }

    /// columns made of other windows start over
    #[test]
    fn other_windows_start_over() {
        assert_eq!(keep_sizes(&grid(&[&["a"], &["b"]]), &grid(&[&["c"], &["d"], &["e"]]), Some(&set())), None);
        assert_eq!(keep_sizes(&grid(&[&["a"]]), &grid(&[&["a"]]), None), None);
    }

    /// a column that lost its sizes is shared out alone
    #[test]
    fn a_column_without_sizes() {
        let kept = sizes(&[0.5, 0.5], &[&[], &[0.6, 0.4]]);
        let laid = grid_boxes(&grid(&[&["a"], &["b", "c"]]), Some(&kept), size(1000.0, 600.0), ROOM_TILING, GAP);
        assert_eq!(laid["a"].height, 600.0);
        assert_eq!((laid["b"].height * 10.0).round() / 10.0, 352.8);
    }
}

mod a_window_placed_by_hand {
    use super::*;

    const SURFACE: Size = Size { width: 1000.0, height: 700.0 };

    /// stays reachable and no bigger than the screen
    #[test]
    fn stays_reachable() {
        assert_eq!(clamp_box(rect(1500.0, 900.0, 2000.0, 300.0), SURFACE), rect(880.0, 644.0, 1000.0, 300.0));
        // a screen smaller than what must stay visible: no panic
        assert_eq!(clamp_box(rect(0.0, 0.0, 400.0, 300.0), size(100.0, 40.0)), rect(-20.0, 0.0, 100.0, 40.0));
    }

    /// is never smaller than a readable window
    #[test]
    fn never_too_small() {
        assert_eq!(clamp_box(rect(0.0, 0.0, 100.0, 50.0), SURFACE), rect(0.0, 0.0, 320.0, 192.0));
    }

    /// grows from the corner it is pulled by
    #[test]
    fn grows_from_its_corner() {
        assert_eq!(resize_box(rect(100.0, 100.0, 400.0, 300.0), Edge::Nw, -50.0, -50.0), rect(50.0, 50.0, 450.0, 350.0));
    }

    /// shrinks no further than a readable window, its other corner still
    #[test]
    fn shrinks_no_further() {
        assert_eq!(resize_box(rect(100.0, 100.0, 400.0, 300.0), Edge::Nw, 200.0, 200.0), rect(180.0, 208.0, 320.0, 192.0));
    }
}

mod the_magnets {
    use super::*;

    const SURFACE: Size = Size { width: 1000.0, height: 700.0 };

    /// a window near the edge sticks to it, with a guide
    #[test]
    fn sticks_to_the_edge() {
        let snapped = snap_move(rect(17.0, 100.0, 300.0, 300.0), &[], SURFACE);
        assert_eq!(snapped.rect.left, GAP);
        assert_eq!(snapped.guides, [Guide { axis: Axis::X, at: GAP, from: 0.0, to: 700.0 }]);
    }

    /// a window near another sits beside it, a gutter apart
    #[test]
    fn sits_beside_another() {
        let other = rect(600.0, 0.0, 300.0, 300.0);
        assert_eq!(snap_move(rect(283.0, 100.0, 300.0, 300.0), &[other], SURFACE).rect.left, 288.0);
    }

    /// far from everything nothing moves
    #[test]
    fn far_from_everything() {
        let snapped = snap_move(rect(32.0, 100.0, 300.0, 300.0), &[], SURFACE);
        assert_eq!((snapped.rect.left, snapped.guides.len()), (32.0, 0));
    }

    /// only the edge being pulled sticks
    #[test]
    fn only_the_pulled_edge() {
        let other = rect(517.0, 0.0, 300.0, 300.0);
        assert_eq!(snap_resize(rect(100.0, 100.0, 400.0, 300.0), Edge::E, &[other], SURFACE).rect, rect(100.0, 100.0, 405.0, 300.0));
    }
}

mod the_edges_of_the_screen {
    use super::*;

    const SURFACE: Size = Size { width: 1200.0, height: 800.0 };

    /// the side is a half
    #[test]
    fn side() {
        assert_eq!(zone_at(at(2.0, 400.0), SURFACE), Some(Zone::Left));
    }

    /// the corner is a quarter
    #[test]
    fn corner() {
        assert_eq!(zone_at(at(2.0, 5.0), SURFACE), Some(Zone::TopLeft));
    }

    /// the top is the whole screen
    #[test]
    fn top() {
        assert_eq!(zone_at(at(600.0, 2.0), SURFACE), Some(Zone::Full));
    }

    /// the middle is nothing
    #[test]
    fn middle() {
        assert_eq!(zone_at(at(600.0, 400.0), SURFACE), None);
    }

    /// a half leaves the gutters
    #[test]
    fn half() {
        assert_eq!(zone_box(Zone::Right, SURFACE), rect(606.0, 12.0, 582.0, 776.0));
    }

    /// a quarter leaves the gutters
    #[test]
    fn quarter() {
        assert_eq!(zone_box(Zone::BottomLeft, SURFACE), rect(12.0, 406.0, 582.0, 382.0));
    }
}

mod new_windows {
    use super::*;

    const SURFACE: Size = Size { width: 1000.0, height: 700.0 };
    const NEW: Size = Size { width: 400.0, height: 300.0 };

    /// the first one goes to the corner
    #[test]
    fn first() {
        assert_eq!(cascade(None, NEW, SURFACE), rect(12.0, 12.0, 400.0, 300.0));
    }

    /// the next ones step down and right
    #[test]
    fn next() {
        assert_eq!(cascade(Some(rect(12.0, 12.0, 400.0, 300.0)), NEW, SURFACE), rect(44.0, 44.0, 400.0, 300.0));
    }

    /// back to the corner rather than out of the screen
    #[test]
    fn back_to_the_corner() {
        assert_eq!(cascade(Some(rect(580.0, 380.0, 400.0, 300.0)), NEW, SURFACE), rect(12.0, 12.0, 400.0, 300.0));
    }
}

mod read_back {
    use super::*;

    const BOX: Rect = Rect { left: 0.1, top: 0.2, width: 0.3, height: 0.4 };

    fn saved() -> Value {
        json!({ "left": 0.1, "top": 0.2, "width": 0.3, "height": 0.4 })
    }

    /// nothing saved has every window docked
    #[test]
    fn nothing_saved() {
        assert_eq!(sanitize_windows(&Value::Null, &[]), WindowsPreference { version: 3, free: free(&[], &[]), sizes: None });
    }

    /// keeps what is sound and drops the rest
    #[test]
    fn keeps_what_is_sound() {
        let read = sanitize_windows(&json!({ "version": 3, "free": { "boxes": { "a": { "left": null }, "b": saved() }, "order": ["b", 7] } }), &[]);
        assert_eq!(read.free, free(&[("b", BOX)], &["b"]));
    }

    /// an older preference keeps the focus arrangement only
    #[test]
    fn an_older_preference() {
        let read = sanitize_windows(
            &json!({
                "version": 2,
                "free": { "room": { "boxes": { "r": saved() }, "order": ["r"] }, "focus": { "boxes": { "a": saved() }, "order": ["a"] } },
                "sizes": { "focus": { "columns": [0.5, 0.5], "rows": [[1], [1]] } },
            }),
            &[],
        );
        let sizes = GridSizes { columns: vec![0.5, 0.5], rows: vec![vec![1.0], vec![1.0]] };
        assert_eq!(read, WindowsPreference { version: 3, free: free(&[("a", BOX)], &["a"]), sizes: Some(sizes) });
    }

    /// before version 2, focus saved in free mode has its open windows floating, in the grid has them docked
    #[test]
    fn before_version_two() {
        let old = |mode| json!({ "mode": { "focus": mode }, "free": { "focus": { "boxes": { "a": saved(), "gone": saved() }, "order": ["gone", "a"] } } });
        assert_eq!(sanitize_windows(&old("free"), &["a", "b"]).free, free(&[("a", BOX)], &["a"]));
        assert_eq!(sanitize_windows(&old("grid"), &["a", "b"]).free, free(&[], &[]));
    }

    /// a broken old preference never throws
    #[test]
    fn broken_never_panics() {
        for raw in [
            json!(null),
            json!(7),
            json!("x"),
            json!([]),
            json!({ "mode": "free", "free": [] }),
            json!({ "mode": { "focus": "free" }, "free": { "focus": "x" } }),
            json!({ "version": 3, "free": { "boxes": { "a": 3 } } }),
        ] {
            assert_eq!(sanitize_windows(&raw, &["a"]).free, free(&[], &[]), "{raw}");
        }
    }

    /// drops sizes that are not shares of the whole
    #[test]
    fn drops_bad_sizes() {
        assert_eq!(sanitize_windows(&json!({ "version": 3, "sizes": { "columns": [1.5, -0.5], "rows": [] } }), &[]).sizes, None);
        let read = sanitize_windows(&json!({ "version": 3, "sizes": { "columns": [0.5, 0.5], "rows": [[0, 1], [0.5, 0.5]] } }), &[]);
        assert_eq!(read.sizes, Some(GridSizes { columns: vec![0.5, 0.5], rows: vec![vec![], vec![0.5, 0.5]] }));
    }

    /// a window closed floats nowhere any more
    #[test]
    fn closed_floats_nowhere() {
        assert_eq!(without_window(&free(&[("a", BOX)], &["a"]), "a"), free(&[], &[]));
    }

    #[test]
    fn what_is_written_is_read_back_by_the_page_and_here() {
        let kept = WindowsPreference { version: 3, free: free(&[("a", BOX)], &["a"]), sizes: Some(GridSizes { columns: vec![1.0], rows: vec![vec![1.0]] }) };
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written, json!({ "version": 3, "free": { "boxes": { "a": saved() }, "order": ["a"] }, "sizes": { "columns": [1.0], "rows": [[1.0]] } }));
        assert_eq!(sanitize_windows(&written, &[]), kept);
    }
}

mod docked {
    use super::*;

    const BOX: Rect = Rect { left: 0.1, top: 0.1, width: 0.3, height: 0.4 };

    fn docked(columns: &[&[&str]], id: &str, to: Option<DropSlot>, max: usize, tiling: Tiling) -> Option<Vec<Vec<String>>> {
        super::super::docking::dock(&grid(columns), id, to, max, tiling)
    }

    /// a mod takes a slot of its own name
    #[test]
    fn a_mod_slot() {
        assert_eq!(mod_slot("chiffres"), "mod:chiffres");
        assert_eq!(mod_of_slot("mod:chiffres"), Some("chiffres"));
        assert_eq!(mod_of_slot("s1"), None);
    }

    /// tells the sessions from the mods
    #[test]
    fn sessions_and_mods() {
        let columns = grid(&[&["s1", "mod:a"], &["s2"]]);
        assert_eq!(sessions_in(&columns), ["s1", "s2"]);
        assert_eq!(mods_in(&columns), ["a"]);
        assert_eq!(mods_only(&columns), grid(&[&["mod:a"]]));
    }

    /// the docked ones, then the floating ones from back to front
    #[test]
    fn docked_then_floating() {
        assert_eq!(open_sessions(&grid(&[&["s1", "mod:a"]]), &free(&[("s3", BOX), ("s2", BOX)], &["s2", "s3"])), ["s1", "s2", "s3"]);
    }

    /// a box without an order still counts
    #[test]
    fn a_box_without_an_order() {
        assert_eq!(open_sessions(&[], &free(&[("s2", BOX)], &[])), ["s2"]);
    }

    /// takes the first place with room when not told where
    #[test]
    fn first_place_with_room() {
        assert_eq!(docked(&[&["a"]], "b", None, 2, ROOM_TILING), Some(grid(&[&["a", "b"]])));
        assert_eq!(docked(&[], "b", None, 2, ROOM_TILING), Some(grid(&[&["b"]])));
        assert_eq!(docked(&[], "b", column(1, 2), 2, ROOM_TILING), Some(grid(&[&["b"]])));
    }

    /// goes where it was dropped
    #[test]
    fn where_it_was_dropped() {
        assert_eq!(docked(&[&["a", "b"], &["c"]], "d", column(0, 1), 2, ROOM_TILING), Some(grid(&[&["a", "d", "b"], &["c"]])));
        assert_eq!(docked(&[&["a"], &["c"]], "mod:m", column(1, 0), 2, ROOM_TILING), Some(grid(&[&["a"], &["mod:m", "c"]])));
    }

    /// takes a column of its own on the side of a column while the columns fit
    #[test]
    fn its_own_column_while_they_fit() {
        assert_eq!(docked(&[&["a"], &["b"]], "c", beside(0, 0, Beside::After), 3, FOCUS_TILING), Some(grid(&[&["a"], &["c"], &["b"]])));
        assert_eq!(docked(&[&["a"], &["b"]], "c", beside(0, 0, Beside::After), 2, ROOM_TILING), Some(grid(&[&["c", "a"], &["b"]])));
    }

    /// a full column sends it to the first place with room
    #[test]
    fn a_full_column() {
        assert_eq!(docked(&[&["a", "b", "c"], &["d"]], "e", column(0, 1), 2, ROOM_TILING), Some(grid(&[&["a", "b", "c"], &["d", "e"]])));
    }

    /// a new column beyond the last one
    #[test]
    fn beyond_the_last() {
        assert_eq!(docked(&[&["a"]], "b", column(1, 0), 2, ROOM_TILING), Some(grid(&[&["a"], &["b"]])));
    }

    /// refuses when the grid is full
    #[test]
    fn a_full_grid() {
        assert_eq!(docked(&[&["a", "b", "c"], &["d", "e", "f"]], "g", column(0, 0), 2, ROOM_TILING), None);
    }

    /// a window already docked moves there
    #[test]
    fn already_docked() {
        assert_eq!(docked(&[&["a", "b"]], "b", column(1, 0), 2, ROOM_TILING), Some(grid(&[&["a"], &["b"]])));
    }

    /// leaves the grid and comes to the front
    #[test]
    fn leaves_the_grid() {
        let (columns, floating) = float(&grid(&[&["a", "b"], &["c"]]), &free(&[("z", BOX)], &["z"]), "b", BOX, ROOM_TILING);
        assert_eq!(columns, grid(&[&["a"], &["c"]]));
        assert_eq!(floating, free(&[("z", BOX), ("b", BOX)], &["z", "b"]));
    }

    /// a floating one moved comes to the front
    #[test]
    fn moved_comes_to_the_front() {
        let to = Rect { left: 0.5, ..BOX };
        let (columns, floating) = float(&grid(&[&["a"]]), &free(&[("b", BOX), ("c", BOX)], &["b", "c"]), "b", to, ROOM_TILING);
        assert_eq!(columns, grid(&[&["a"]]));
        assert_eq!(floating.order, ["c", "b"]);
        assert_eq!(floating.boxes["b"].left, 0.5);
    }

    /// docked again, it floats no more
    #[test]
    fn docked_again() {
        assert_eq!(unfloat(&free(&[("b", BOX)], &["b"]), "b"), free(&[], &[]));
    }

    /// docks every floating window, the mods after the sessions
    #[test]
    fn tidies() {
        let mods = ["mod:m".to_string()];
        let (columns, floating) = tidy_all(&grid(&[&["a"]]), &free(&[("c", BOX), ("b", BOX)], &["b", "c"]), &mods, 2, ROOM_TILING);
        assert_eq!(columns, grid(&[&["a", "b", "c"], &["mod:m"]]));
        assert_eq!(floating, free(&[], &[]));
    }

    /// the ones with no room left keep floating
    #[test]
    fn no_room_left() {
        let (columns, floating) = tidy_all(&grid(&[&["a", "b", "c"], &["d", "e"]]), &free(&[("f", BOX), ("g", BOX)], &["f", "g"]), &[], 2, ROOM_TILING);
        assert_eq!(columns, grid(&[&["a", "b", "c"], &["d", "e", "f"]]));
        assert_eq!(floating, free(&[("g", BOX)], &["g"]));
    }

    fn dock_point(x: f64, y: f64) -> Option<DropSlot> {
        let slots = [Placed { id: "a", column: 0, row: 0, rect: rect(0.0, 0.0, 400.0, 600.0) }, Placed { id: "b", column: 1, row: 0, rect: rect(412.0, 0.0, 400.0, 600.0) }];
        dock_at(&slots, at(x, y), 2, FOCUS_TILING)
    }

    /// over the title of a window, before it
    #[test]
    fn over_the_title() {
        assert_eq!(dock_point(200.0, 20.0), column(0, 0));
    }

    /// over its bottom, after it
    #[test]
    fn over_the_bottom() {
        assert_eq!(dock_point(600.0, 590.0), column(1, 1));
    }

    /// on the side of a column, a column of its own
    #[test]
    fn on_the_side() {
        assert_eq!(dock_point(10.0, 300.0), beside(0, 0, Beside::Before));
    }

    /// in the middle of a window, it floats
    #[test]
    fn in_the_middle() {
        assert_eq!(dock_point(200.0, 300.0), None);
    }

    const AREA: Rect = Rect { left: 100.0, top: 0.0, width: 200.0, height: 100.0 };

    /// inside
    #[test]
    fn inside() {
        assert!(within(AREA, at(150.0, 50.0), 0.0));
    }

    /// a little away, within the margin
    #[test]
    fn a_little_away() {
        assert!(within(AREA, at(70.0, 50.0), 48.0));
    }

    /// far away
    #[test]
    fn far_away() {
        assert!(!within(AREA, at(20.0, 50.0), 48.0));
    }

    /// goes to the next column, stops at the edge
    #[test]
    fn keyboard_next_column() {
        let columns = grid(&[&["a"], &["b"]]);
        assert_eq!(shift_slot(&columns, "a", Beside::After), beside(1, 0, Beside::After));
        assert_eq!(shift_slot(&columns, "a", Beside::Before), None);
    }

    /// leaves a shared column for one of its own
    #[test]
    fn keyboard_leaves_a_shared_column() {
        assert_eq!(shift_slot(&grid(&[&["a", "b"]]), "b", Beside::After), beside(0, 0, Beside::After));
    }

    /// docks a floating one on the side it goes to
    #[test]
    fn keyboard_docks_a_floating_one() {
        assert_eq!(shift_slot(&grid(&[&["a"], &["b"]]), "c", Beside::Before), beside(0, 0, Beside::Before));
        assert_eq!(shift_slot(&[], "c", Beside::After), column(0, 0));
    }
}

mod taken_out {
    use super::*;

    fn targets() -> [OutTarget; 3] {
        [OutTarget::Session { session_id: "a1-b2".into() }, OutTarget::Mod { mod_id: "my_mod".into() }, OutTarget::Browser { session_id: "a1-b2".into(), lane: 3 }]
    }

    /// has one key per window, read back as it was
    #[test]
    fn one_key_per_window() {
        for target in targets() {
            assert_eq!(parse_out(&out_key(&target)), Some(target));
        }
        assert_eq!(targets().iter().map(out_key).collect::<Vec<_>>(), ["session:a1-b2", "mod:my_mod", "browser:a1-b2:3"]);
    }

    /// refuses a key that names nothing it knows
    #[test]
    fn refuses_unknown_keys() {
        for key in [
            "",
            "session",
            "session:",
            "session:a/b",
            "session:a:1",
            "mod:a:b",
            "browser:a",
            "browser:a:x",
            "browser:a:1:2",
            "room:a",
            "session:../x",
            "session:é",
            "browser:a:+1",
            "browser:a:123",
            "browser:a:",
        ] {
            assert_eq!(parse_out(key), None, "{key}");
        }
    }

    /// opens on its own page, and goes back through a link of the main page
    #[test]
    fn page_and_back_link() {
        assert_eq!(out_path(&targets()[2]), "/?out=browser%3Aa1-b2%3A3");
        assert_eq!(targets().iter().map(back_hash).collect::<Vec<_>>(), ["session=a1-b2", "mod=my_mod", "browser=a1-b2:3"]);
        for target in targets() {
            assert_eq!(parse_back_hash(&format!("#{}", back_hash(&target))), Some(target));
        }
        assert_eq!(parse_back_hash("#settings"), None);
    }

    /// belongs to its session, a browser as much as the conversation
    #[test]
    fn belongs_to_its_session() {
        assert!(is_of_session(&targets()[0], "a1-b2"));
        assert!(is_of_session(&targets()[2], "a1-b2"));
        assert!(!is_of_session(&targets()[1], "my_mod"));
    }

    #[test]
    fn a_window_opens_at_the_size_of_what_it_shows() {
        let [session, module, browser] = targets();
        assert_eq!(out_size(&session, None), size(520.0, 720.0));
        assert_eq!(out_size(&module, None), size(360.0, 331.0));
        assert_eq!(out_size(&module, Some(size(500.0, 200.0))), size(500.0, 251.0));
        assert_eq!(out_size(&browser, None), size(640.0, 396.0));
        let simulator = OutTarget::Browser { session_id: "a".into(), lane: crate::rules::simulator::SIMULATOR_LANE as _ };
        assert_eq!(out_size(&simulator, None), size(360.0, 800.0));
    }
}

mod floating_browser {
    use super::BrowserFormat::{Desktop, Mobile};
    use super::*;

    const SCREEN: Surface = Surface { width: 1600.0, height: 1000.0, top: None };

    /// the page's height per pixel of width, title bar aside
    fn proportion(rect: Rect) -> f64 {
        (rect.height - PIP_HEAD) / rect.width
    }

    /// opens small at the bottom left, its page without bands
    #[test]
    fn opens_small_at_the_bottom_left() {
        let height = f64::round(202.5 + PIP_HEAD);
        assert_eq!(fit_pip(None, &Desktop, SCREEN), rect(PIP_MARGIN, 1000.0 - PIP_MARGIN - height, 360.0, height));
    }

    /// turns into a phone in the corner it was in, tall enough to read
    #[test]
    fn turns_into_a_phone() {
        let phone = fit_pip(Some(rect(PIP_MARGIN, PIP_MARGIN, 480.0, 306.0)), &Mobile, SCREEN);
        assert_eq!(phone.height, 680.0);
        assert!((proportion(phone) - 844.0 / 390.0).abs() < 0.01);
        assert_eq!((phone.left, phone.top), (PIP_MARGIN, PIP_MARGIN));
    }

    /// is never taller than the window
    #[test]
    fn never_taller() {
        let phone = fit_pip(None, &Mobile, Surface { width: 800.0, height: 400.0, top: None });
        assert!(phone.height <= 400.0 - 2.0 * PIP_MARGIN);
    }

    /// keeps its title bar within the window and sticks to an edge brought near
    #[test]
    fn sticks_to_edges() {
        assert_eq!(place_pip(rect(-300.0, 5000.0, 480.0, 306.0), SCREEN), rect(PIP_MARGIN, 1000.0 - PIP_MARGIN - 306.0, 480.0, 306.0));
        assert_eq!(place_pip(rect(25.0, 300.0, 480.0, 306.0), SCREEN).left, PIP_MARGIN);
        assert_eq!(place_pip(rect(60.0, 300.0, 480.0, 306.0), SCREEN).left, 60.0);
    }

    /// stays under the header, which may wrap on several lines
    #[test]
    fn under_the_header() {
        let wrapped = Surface { top: Some(160.0), ..SCREEN };
        assert_eq!(place_pip(rect(40.0, 20.0, 480.0, 306.0), wrapped).top, 160.0);
        assert_eq!(fit_pip(None, &Desktop, Surface { width: 800.0, height: 380.0, top: Some(160.0) }).top, 160.0);
        let phone = fit_pip(None, &Mobile, Surface { width: 800.0, height: 700.0, top: Some(160.0) });
        assert!(phone.top >= 160.0 && phone.top + phone.height <= 700.0 - PIP_MARGIN);
    }

    /// keeps the page’s proportions when pulled, its opposite corner in place
    #[test]
    fn keeps_proportions_when_pulled() {
        let start = rect(1000.0, 600.0, 480.0, 306.0);
        let bigger = resize_pip(start, Edge::Nw, -160.0, 0.0, &Desktop, SCREEN);
        assert_eq!((bigger.width, bigger.height), (640.0, 360.0 + PIP_HEAD));
        assert_eq!((bigger.left + bigger.width, bigger.top + bigger.height), (start.left + start.width, start.top + start.height));
        let taller = resize_pip(start, Edge::S, 0.0, 90.0, &Desktop, SCREEN);
        assert_eq!((taller.height, taller.top), (start.height + 90.0, start.top));
    }

    fn state(url: &str) -> BrowserState {
        BrowserState { tabs: vec![BrowserTab { id: "t".into(), url: url.into(), title: String::new() }], active: Some("t".into()), ..Default::default() }
    }

    /// floats a browser that goes to a page, not one that opens blank or stays where it is
    #[test]
    fn floats_one_that_goes_to_a_page() {
        assert!(!went_to_page(None, Some(&state("about:blank"))));
        assert!(went_to_page(Some(&state("about:blank")), Some(&state("http://localhost:3000/"))));
        assert!(!went_to_page(Some(&state("http://localhost:3000/")), Some(&state("http://localhost:3000/"))));
        assert!(!went_to_page(Some(&state("http://localhost:3000/")), None));
    }

    /// is no smaller than a page one can still make out
    #[test]
    fn no_smaller() {
        assert_eq!(resize_pip(rect(100.0, 100.0, 480.0, 306.0), Edge::E, -1000.0, 0.0, &Desktop, SCREEN).width, 240.0);
    }
}

mod below_the_list {
    use super::*;

    /// the order of the page's NEEDS: the most urgent first
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Need {
        Ask,
        Error,
        Finished,
    }

    fn row(need: Option<Need>) -> HiddenRow<Need> {
        HiddenRow { need, count: 1, row: true }
    }

    /// says what waits for the user below, in the colour of the most urgent
    #[test]
    fn says_what_waits_below() {
        use Need::{Ask, Error, Finished};
        let below = |need, count| Some(Below { need, count });
        assert_eq!(below_of::<Need>(&[]), None);
        assert_eq!(below_of::<Need>(&[row(None), row(None)]), below(None, 2));
        assert_eq!(below_of(&[row(None), row(Some(Finished))]), below(Some(Finished), 1));
        assert_eq!(below_of(&[row(Some(Finished)), row(Some(Error))]), below(Some(Error), 2));
        assert_eq!(below_of(&[row(Some(Finished)), HiddenRow { need: Some(Ask), count: 3, row: false }]), below(Some(Ask), 4));
    }
}

mod shape_of_a_picture {
    use super::*;

    /// reads a size, a named ratio or a word of the request, else a square
    #[test]
    fn reads_the_request() {
        assert_eq!(asked_ratio("A banner, 1200 x 500 px"), 2.4);
        assert_eq!(asked_ratio("une affiche 1024×1536"), 1024.0 / 1536.0);
        assert_eq!(asked_ratio("a lighthouse, 16:9, flat colours"), 16.0 / 9.0);
        assert_eq!(asked_ratio("une illustration, format portrait"), 2.0 / 3.0);
        assert_eq!(asked_ratio("a clock showing 10:30"), 1.0);
        assert_eq!(asked_ratio("un phare"), 1.0);
    }

    /// holds extreme shapes, and knows nothing of a picture without its size
    #[test]
    fn holds_extreme_shapes() {
        assert_eq!(asked_ratio("9000 x 100"), 4.0);
        assert_eq!(picture_ratio(Some(100.0), Some(4000.0)), Some(0.4));
        assert_eq!(picture_ratio(Some(1200.0), Some(500.0)), Some(2.4));
        assert_eq!(picture_ratio(None, None), None);
        assert_eq!(picture_ratio(Some(0.0), Some(500.0)), None);
    }

    /// Only ASCII letters and digits make a word for the page: a language written without spaces keeps its ratio.
    #[test]
    fn reads_a_request_written_without_spaces() {
        assert_eq!(asked_ratio("比例16:9的图"), 16.0 / 9.0);
        assert_eq!(asked_ratio("画像1024x768です"), 1024.0 / 768.0);
        assert_eq!(asked_ratio("做一个banner图"), 3.0 / 2.0);
    }
}

mod page_boxes {
    use super::*;

    /// two windows side by side on half pixels end on the stack edge and keep their gap
    #[test]
    fn half_pixels() {
        let area = size(1596.0, 600.0);
        let laid = grid_boxes(&grid(&[&["a"], &["b"]]), None, area, FOCUS_TILING, 1.0);
        let (first, second) = (whole_pixels(laid["a"]), whole_pixels(laid["b"]));
        assert_eq!(second.left + second.width, area.width);
        assert_eq!(second.left - (first.left + first.width), 1.0);
    }

    #[test]
    fn halves_round_as_the_page_rounds_them() {
        assert_eq!(whole_pixels(rect(-2.5, 2.5, 5.0, 5.0)), rect(-2.0, 3.0, 5.0, 5.0));
    }

    #[test]
    fn floating_windows_stay_under_the_header_and_over_the_bottom_strip() {
        let window = size(1200.0, 800.0);
        assert_eq!(floating_surface(window, Some(55.6), None), Surface { width: 1200.0, height: 800.0, top: Some(68.0) });
        assert_eq!(floating_surface(window, None, Some(699.5)), Surface { width: 1200.0, height: 700.0, top: Some(12.0) });
    }
}

mod the_dock {
    use super::*;
    use crate::state::Change;
    use crate::state::layout::Change::{Carried, Covered, Floating, ModPlaced, Slots};

    fn said(effects: &mut Effects) -> Vec<Change> {
        std::mem::take(&mut effects.changes)
    }

    #[test]
    fn says_a_change_only_when_something_moved() {
        let (mut layout, mut effects) = (Layout::default(), Effects::default());
        let one = boxes(&[("m", rect(1.0, 2.0, 3.0, 4.0))]);
        layout.publish_slots(one.clone(), &mut effects);
        assert_eq!(said(&mut effects), [Change::from(Slots)]);
        layout.publish_slots(one.clone(), &mut effects);
        assert_eq!(said(&mut effects), []);
        assert_eq!(layout.slots(), &one);

        layout.note_floating("m", Some(rect(0.0, 0.0, 9.0, 9.0)), &mut effects);
        layout.note_floating("m", Some(rect(0.0, 0.0, 9.0, 9.0)), &mut effects);
        assert_eq!(said(&mut effects), [Change::from(Floating)]);
        layout.note_floating("m", None, &mut effects);
        layout.note_floating("m", None, &mut effects);
        assert_eq!(said(&mut effects), [Change::from(Floating)]);
        assert!(layout.floating().is_empty());

        layout.carry(Some(("m".into(), rect(0.0, 0.0, 9.0, 9.0))), &mut effects);
        layout.carry(Some(("m".into(), rect(0.0, 0.0, 9.0, 9.0))), &mut effects);
        assert_eq!(said(&mut effects), [Change::from(Carried)]);
        assert_eq!(layout.carried(), Some(("m", rect(0.0, 0.0, 9.0, 9.0))));

        layout.cover(true, &mut effects);
        layout.cover(true, &mut effects);
        assert_eq!(said(&mut effects), [Change::from(Covered)]);
        assert!(layout.covered());

        layout.note_mod_placed(&mut effects);
        layout.note_mod_placed(&mut effects);
        assert_eq!(said(&mut effects), [Change::from(ModPlaced), Change::from(ModPlaced)]);
        assert_eq!(layout.placed(), 2);
    }
}
