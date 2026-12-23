//! The window: the list on the left, the conversation and the message box, the mod on the right.

use std::time::Duration;

use atrium_core::link::{News, Outbox};
use atrium_core::state::{Change, Effects, State};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::*;

use crate::composer::Composer;
use crate::feed::Feed;
use crate::list::SessionList;
use crate::modview::ModView;

/// What the views read, and subscribe to for what changed.
pub type Model = Entity<State>;

/// What a message of the server changed.
pub struct Changed(pub Change);
/// A message of the server the state does not read, as it came, for a part that does.
pub struct Heard(pub String);

impl EventEmitter<Changed> for State {}
impl EventEmitter<Heard> for State {}

/// News from the server reaches the window at most this often.
const FRAME: Duration = Duration::from_millis(16);

/// Edits the state, tells the views what changed and asks the server for what is missing.
pub fn change(model: &Model, outbox: &Outbox, cx: &mut App, edit: impl FnOnce(&mut State) -> Effects) {
    let ask = model.update(cx, |state, cx| {
        let effects = edit(state);
        for change in effects.changes {
            cx.emit(Changed(change));
        }
        effects.ask
    });
    outbox.ask(ask);
}

/// The state, kept up to date with what comes from the server.
pub fn follow(outbox: Outbox, mut news: UnboundedReceiver<News>, cx: &mut App) -> Model {
    let model = cx.new(|_| State::default());
    let heard = model.clone();
    cx.spawn(async move |cx| {
        while let Some(first) = news.next().await {
            let mut batch = vec![first];
            while let Ok(more) = news.try_recv() {
                batch.push(more);
            }
            cx.update(|cx| {
                for one in batch {
                    match one {
                        News::Message(message) => change(&heard, &outbox, cx, |state| state.apply(*message)),
                        News::Gone => change(&heard, &outbox, cx, State::lost),
                        News::Other(text) => heard.update(cx, |_, cx| cx.emit(Heard(text))),
                    }
                }
            });
            cx.background_executor().timer(FRAME).await;
        }
    })
    .detach();
    model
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
    pub fn new(outbox: Outbox, news: UnboundedReceiver<News>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = follow(outbox.clone(), news, cx);
        cx.subscribe(&model, |_, _, Changed(change): &Changed, cx| {
            if *change == Change::Server {
                cx.notify();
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

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::{Heard, follow};
    use atrium_core::link::{self, Link, News};
    use gpui_kit::TestAppContext;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[gpui_kit::test]
    fn what_the_state_does_not_read_reaches_a_part(cx: &mut TestAppContext) {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (send, news) = futures::channel::mpsc::unbounded();
        let heard: Rc<RefCell<Vec<String>>> = Rc::default();
        let kept = heard.clone();
        let _subscription = cx.update(|cx| {
            let model = follow(outbox, news, cx);
            cx.subscribe(&model, move |_, Heard(text): &Heard, _| kept.borrow_mut().push(text.clone()))
        });
        send.unbounded_send(News::Other(r#"{"t":"terminalOutput"}"#.into())).unwrap();
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), [r#"{"t":"terminalOutput"}"#]);
    }
}
