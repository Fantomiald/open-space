use rune::{El, col, el};

use super::{Bench, Desk};
use crate::kit::tiles;

const ROOM: f32 = 3.0 * 100.0 + 2.0 * tiles::ACROSS;

fn bins() -> impl Iterator<Item = El> {
    let size = (tiles::width(ROOM, 100.0), 60.0);
    (0..4).map(move |rank| tiles::action(rank, ROOM, size, el().key(format!("bin-{rank}")).size(24.0, 24.0)))
}

#[test]
fn the_button_of_a_tile_is_under_its_picture_wherever_the_line_breaks() {
    let bench = Bench::of(Desk::default(), |_, _| col().w(ROOM).children(bins().collect::<Vec<_>>()));
    let [first, last, under] = [0, 2, 3].map(|rank| bench.element(&format!("bin-{rank}")).rect);
    assert_eq!((first[0], last[0]), (76.0, 76.0 + 2.0 * (100.0 + tiles::ACROSS)));
    assert_eq!((first[1], under[0], under[1]), (64.0, 76.0, 64.0 + 60.0 + 26.0 + tiles::DOWN));
}
