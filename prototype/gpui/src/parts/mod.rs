//! The pieces of the interface that can be shown alone, with `--part <name>`: one file each.

mod diff;
mod graph;
mod picture;
mod terminal;

use atrium_core::Part;
use atrium_core::link::{Link, Outbox};
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::window::Model;

/// What a part is given: the state (which also says what changed, and hands over what it does not read: `Changed` and
/// `Heard`), the way to the server, and the pair link for what is fetched over HTTP.
#[allow(dead_code)] // no part reads them yet
pub struct Given {
    pub model: Model,
    pub outbox: Outbox,
    pub link: Link,
}

/// A part alone in the window.
pub struct Alone(AnyView);

impl Render for Alone {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(cx.theme().background).text_color(cx.theme().foreground).child(self.0.clone())
    }
}

pub fn alone(part: Part, given: Given, window: &mut Window, cx: &mut App) -> Entity<Alone> {
    let view = match part {
        Part::Graph => graph::view(given, window, cx),
        Part::Terminal => terminal::view(given, window, cx),
        Part::Picture => picture::view(given, window, cx),
        Part::Diff => diff::view(given, window, cx),
    };
    cx.new(|_| Alone(view))
}

/// A part that is not written yet.
struct Nothing(&'static str);

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_3().child(format!("{}: nothing yet", self.0))
    }
}
