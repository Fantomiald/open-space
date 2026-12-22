//! The window: the list on the left, the conversation and the message box, the mod on the right.

use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::*;
use serde_json::json;

use crate::composer::Composer;
use crate::feed::Feed;
use crate::link::{News, Outbox};
use crate::list::SessionList;
use crate::modview::ModView;
use crate::state::{Change, Effects, State};

/// What the views read, and subscribe to for what changed.
pub type Model = Entity<State>;

impl EventEmitter<Change> for State {}

/// News from the server reaches the window at most this often.
const FRAME: Duration = Duration::from_millis(16);

/// Edits the state, tells the views what changed and asks the server for what is missing.
pub fn change(model: &Model, outbox: &Outbox, cx: &mut App, edit: impl FnOnce(&mut State) -> Effects) {
    let ask = model.update(cx, |state, cx| {
        let effects = edit(state);
        for change in effects.changes {
            cx.emit(change);
        }
        effects.ask
    });
    if let Some((id, after)) = ask {
        outbox.send(&json!({ "t": "log", "sessionId": id, "after": after }));
    }
}

pub struct Atrium {
    pub model: Model,
    pub list: Entity<SessionList>,
    pub feed: Entity<Feed>,
    pub composer: Entity<Composer>,
    pub modview: Entity<ModView>,
    panel: bool,
}

impl Atrium {
    pub fn new(outbox: Outbox, mut news: UnboundedReceiver<News>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.new(|_| State::default());
        cx.subscribe(&model, |_, _, change: &Change, cx| {
            if *change == Change::Server {
                cx.notify();
            }
        })
        .detach();
        let (heard, sender) = (model.clone(), outbox.clone());
        cx.spawn(async move |_, cx| {
            while let Some(first) = news.next().await {
                let mut batch = vec![first];
                while let Ok(more) = news.try_recv() {
                    batch.push(more);
                }
                cx.update(|cx| {
                    for one in batch {
                        change(&heard, &sender, cx, |state| match one {
                            News::Message(message) => state.apply(*message),
                            News::Gone => state.lost(),
                        });
                    }
                });
                cx.background_executor().timer(FRAME).await;
            }
        })
        .detach();
        Self {
            list: cx.new(|cx| SessionList::new(model.clone(), outbox.clone(), window, cx)),
            feed: cx.new(|cx| Feed::new(model.clone(), window, cx)),
            composer: cx.new(|cx| Composer::new(model.clone(), outbox, window, cx)),
            modview: cx.new(|cx| ModView::new(model.clone(), window, cx)),
            model,
            panel: true,
        }
    }

    fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        self.panel = !self.panel;
        let shown = self.panel;
        self.modview.update(cx, |modview, cx| modview.set_shown(shown, cx));
        cx.notify();
    }
}

impl Render for Atrium {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, border) = (theme.background, theme.foreground, theme.border);
        let warning = theme.warning;
        let gone = self.model.read(cx).gone().then(|| // black on the warning colour: the theme's own text on it is hard to read
            div().id("server-gone").role(Role::Alert).w_full().px_3().py_1().bg(warning).text_color(black()).child("The Atrium server is gone. Trying again."));
        let toggle = Button::new("mod-panel").label(if self.panel { "Hide mod" } else { "Show mod" }).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(cx)));
        v_flex().size_full().bg(background).text_color(foreground).children(gone).child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_start()
                .child(div().w(px(280.)).h_full().border_r_1().border_color(border).child(self.list.clone()))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(h_flex().w_full().justify_end().p_1().child(toggle))
                        .child(div().flex_1().min_h_0().child(self.feed.clone()))
                        .child(self.composer.clone()),
                )
                .children(self.panel.then(|| div().w(px(320.)).h_full().border_l_1().border_color(border).child(self.modview.clone()))),
        )
    }
}
