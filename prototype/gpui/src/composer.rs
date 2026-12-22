//! The message box.

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::*;

use crate::link::Outbox;
use crate::window::Model;

pub struct Composer {
    /// the text being typed
    pub input: Entity<TextareaState>,
    // not read yet: the box does not send
    #[allow(dead_code)]
    model: Model,
    #[allow(dead_code)]
    outbox: Outbox,
}

impl Composer {
    pub fn new(model: Model, outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8));
        Self { input, model, outbox }
    }
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().p_2().child(Textarea::new(&self.input).aria_label("Message"))
    }
}
