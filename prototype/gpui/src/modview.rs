//! The panel of the first mod.

use gpui_kit::*;

use crate::state::Change;
use crate::window::Model;

pub struct ModView {
    model: Model,
    shown: bool,
}

impl ModView {
    pub fn new(model: Model, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&model, |_, _, change: &Change, cx| {
            if *change == Change::Mods {
                cx.notify();
            }
        })
        .detach();
        Self { model, shown: true }
    }

    /// Told when the panel is closed or opened: a web view stays over the window unless hidden.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shown = shown;
        cx.notify();
    }
}

impl Render for ModView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.model.read(cx).mods().first().map(|first| first.name.clone());
        let line = name.map_or_else(|| "No mod".to_owned(), |name| format!("{name}: not shown yet"));
        div().size_full().p_3().children(self.shown.then_some(line))
    }
}
