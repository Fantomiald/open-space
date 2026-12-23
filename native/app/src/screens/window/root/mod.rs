//! The window's frame: the line that says whether the server is there, the list, the sessions and the mods.

use atrium_core::Part;
use rune::tok::{self, type_};
use rune::{Color, Cx, El, col, el, row, text};

use crate::screens::browser::Browser;
use crate::screens::changes::Changes;
use crate::screens::mods::windows::ModWindows;
use crate::screens::pipelines::graph::Graph;
use crate::screens::sessions::Sessions;
use crate::screens::terminal::Terminal;
use crate::screens::window::stack::Stack;
use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Root;

impl Place for Root {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        let t = tok::theme(cx.system_dark());
        let session = app.state.opened().unwrap_or_default();
        let body = match app.part {
            Some(Part::Graph) => Graph::view(app, cx),
            Some(Part::Terminal) => Terminal::of(app, session, cx),
            Some(Part::Picture) => Browser::of(app, session, cx),
            Some(Part::Diff) => Changes::of(app, session, cx),
            None => row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(col().w(280.0).h_full().child(Sessions::view(app, cx)))
                .child(el().w(1.0).h_full().fill(t.separator))
                .child(Stack::view(app, cx))
                .child(el().w(1.0).h_full().fill(t.separator))
                .child(col().w(320.0).h_full().child(ModWindows::view(app, cx))),
        };
        col().w_full().h_full().child(connection(app, cx)).child(body)
    }
}

/// The line at the top: whether the server is there.
fn connection(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let t = tok::theme(cx.system_dark());
    let (words, warning) = if app.state.gone() {
        ("The Atrium server is gone. Trying again.", true)
    } else if app.connected {
        ("connected", false)
    } else {
        ("Connecting to the server", false)
    };
    let line = row().key("connection").role("status").label(words).w_full().px(12.0).py(4.0);
    let words = text(words).font(type_::LABEL);
    if warning { line.fill(Color::srgb(0xffb866)).child(words.color(Color::srgb(0x040406))) } else { line.child(words.color(t.text_secondary)) }
}
