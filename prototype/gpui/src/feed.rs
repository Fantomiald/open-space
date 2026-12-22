//! The conversation.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::state::{Change, Row};
use crate::window::Model;

/// Only the end of the conversation is shown, as plain text.
const SHOWN: usize = 30;

pub struct Feed {
    model: Model,
}

impl Feed {
    pub fn new(model: Model, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&model, |_, _, _: &Change, cx| cx.notify()).detach();
        Self { model }
    }
}

fn text(row: &Row) -> String {
    match row {
        Row::User(text) => format!("You: {text}"),
        Row::Say(text) => text.clone(),
        Row::Actions { count, failed, tool, detail, .. } => {
            let failures = if *failed == 0 { String::new() } else { format!(", {failed} failed") };
            format!("{tool} {detail} ({count} actions{failures})")
        }
        Row::Error(message) => format!("Error: {message}"),
    }
}

impl Render for Feed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.model.read(cx);
        let rows = state.rows();
        let shown = rows[rows.len().saturating_sub(SHOWN)..].iter().map(text).chain(state.writing().map(str::to_owned));
        v_flex().size_full().justify_end().overflow_hidden().px_3().children(shown.map(|text| div().w_full().flex_shrink_0().py_1().child(text)))
    }
}
