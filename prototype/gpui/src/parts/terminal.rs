//! The terminal: nothing yet.

use gpui_kit::*;

use super::{Given, Nothing};

pub fn view(_: Given, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Nothing("terminal")).into()
}
