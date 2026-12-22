//! The list of sessions.

use gpui_kit::*;

use crate::link::Outbox;
use crate::state::Change;
use crate::window::{Model, change};

pub struct SessionList {
    model: Model,
    outbox: Outbox,
}

impl SessionList {
    pub fn new(model: Model, outbox: Outbox, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&model, |_, _, _: &Change, cx| cx.notify()).detach();
        Self { model, outbox }
    }
}

impl Render for SessionList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.model.read(cx).sessions().len();
        uniform_list(
            "sessions",
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let state = this.model.read(cx);
                state.sessions()[range]
                    .iter()
                    .map(|session| {
                        let (model, outbox, id) = (this.model.clone(), this.outbox.clone(), session.id.clone());
                        let title = session.title.as_deref().unwrap_or_default();
                        div()
                            .id(SharedString::from(session.id.clone()))
                            .w_full()
                            .px_3()
                            .py_1()
                            .truncate()
                            .child(format!("{}  {title}  ({})", session.name, session.state))
                            .on_click(move |_, _, cx| change(&model, &outbox, cx, |state| state.open(&id)))
                    })
                    .collect()
            }),
        )
        .size_full()
    }
}
