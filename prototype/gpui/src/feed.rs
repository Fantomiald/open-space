//! The conversation: a list that follows its end, with the Markdown of the rows in view.

use std::borrow::Cow;
use std::collections::HashMap;

use gpui_kit::base::SelectableText;
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::component::text::{MarkdownExtensions, MarkdownNode, TextView, TextViewState, markdown_ast};
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::*;

use atrium_core::state::{Change, Row};

use crate::window::{Changed, Model};

/// How many Markdown states are kept: those of the rows drawn last. A view that shows more keeps them all.
const KEPT: usize = 32;
/// What a row not drawn yet counts for in the scrollbar, until it is.
const GUESS: Pixels = px(120.);
/// A block nested deeper than this in Markdown's tree is shown as written: the library turns the tree into views one
/// call inside another, on threads with little stack, and a deep enough message would end the program.
const MAX_NESTING: usize = 40;
/// The name of such a block.
const AS_WRITTEN: &str = "as-written";
/// Far past any message: with this much nesting the library runs out of stack while it still reads the text.
const FAR_TOO_DEEP: usize = 150;

pub struct Feed {
    model: Model,
    scroller: Entity<MessageScrollerState>,
    /// a click in the conversation brings the focus here, so that Cmd+C is about what is selected in it
    focus: FocusHandle,
    /// the Markdown of the rows drawn lately, with the frame each was last drawn in
    texts: HashMap<usize, (Entity<TextViewState>, u64)>,
    frame: u64,
    /// the Markdown of the message being written
    writing: Option<Entity<TextViewState>>,
    /// what every Markdown view is given
    extensions: MarkdownExtensions,
    /// how many rows there were at the last change
    rows: usize,
}

impl Feed {
    pub fn new(model: Model, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&model, |this, _, Changed(change): &Changed, cx| this.changed(change, cx)).detach();
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx).with_uniform_item_height(GUESS));
        Self { model, scroller, focus: cx.focus_handle(), texts: HashMap::new(), frame: 0, writing: None, extensions: extensions(), rows: 0 }
    }

    fn changed(&mut self, change: &Change, cx: &mut Context<Self>) {
        match change {
            Change::Opened => {
                self.texts.clear();
                self.writing = None;
                self.rows = self.model.read(cx).rows().len();
                let rows = self.rows;
                self.scroller.update(cx, |scroller, cx| scroller.reset(rows, cx));
                self.sync(rows, cx);
            }
            Change::Rows(from) => self.sync(*from, cx),
            Change::Writing => self.sync(self.rows, cx),
            _ => return,
        }
        cx.notify();
    }

    /// Brings the list and the text being written up to what the state holds; rows changed from `from` on.
    fn sync(&mut self, from: usize, cx: &mut Context<Self>) {
        let state = self.model.read(cx);
        let count = state.rows().len();
        let writing = state.writing().map(str::to_owned);
        let written = state.rows().iter().enumerate().skip(self.rows).find_map(|(row, said)| match said {
            Row::Say(text) => Some((row, text.clone())),
            _ => None,
        });
        // a message of the user's own brings the view back down, as the page does
        let sent = count > self.rows && matches!(state.rows().last(), Some(Row::User(_)));
        // what had changed places: the text being written was after the last row
        let from = from.min(self.rows);
        self.rows = count;
        // the message being written is now a row: its state goes with it, nothing blinks and a selection stays
        if let Some((row, said)) = written
            && let Some(text) = self.writing.take()
        {
            text.update(cx, |text, cx| text.set_text(&readable(&said), cx));
            self.keep(row, text);
        }
        let items = count + usize::from(writing.is_some());
        match (writing, &self.writing) {
            // set_text appends only what is new when the text extends the one shown
            (Some(now), Some(text)) => text.update(cx, |text, cx| text.set_text(&readable(&now), cx)),
            // its state is made when it is first drawn
            (Some(_), None) => {}
            (None, _) => self.writing = None,
        }
        self.scroller.update(cx, |scroller, cx| {
            let had = scroller.item_count();
            if items > had {
                scroller.append(items - had, cx);
            } else {
                scroller.splice(items..had, 0, cx);
            }
            // measured again where they are: the view does not move
            scroller.remeasure_items(from.min(items)..items, cx);
            if sent {
                scroller.scroll_to_end(cx);
            }
        });
    }

    /// A Markdown state that never reads its text without the options. The library takes them only from a view being
    /// laid out, and reads a text given at creation at once, raw HTML and all: so it is made empty, laid out, then filled.
    fn state(&self, source: &str, window: &mut Window, cx: &mut App) -> Entity<TextViewState> {
        let text = cx.new(|cx| TextViewState::markdown("", cx));
        markdown(&text, &self.extensions).into_any_element().layout_as_root(size(AvailableSpace::MinContent, AvailableSpace::MinContent), window, cx);
        text.update(cx, |text, cx| text.set_text(&readable(source), cx));
        text
    }

    /// The Markdown state of a row, made when the row is first drawn.
    fn text(&mut self, row: usize, source: &str, window: &mut Window, cx: &mut App) -> Entity<TextViewState> {
        if let Some((text, drawn)) = self.texts.get_mut(&row) {
            *drawn = self.frame;
            return text.clone();
        }
        let text = self.state(source, window, cx);
        self.keep(row, text.clone());
        text
    }

    fn keep(&mut self, row: usize, text: Entity<TextViewState>) {
        while self.texts.len() >= KEPT {
            // the one drawn longest ago goes, never one of this frame
            let oldest = self.texts.iter().filter(|(_, (_, drawn))| *drawn < self.frame).min_by_key(|(_, (_, drawn))| *drawn).map(|(row, _)| *row);
            let Some(oldest) = oldest else { break };
            self.texts.remove(&oldest);
        }
        self.texts.insert(row, (text, self.frame));
    }

    fn row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = self.model.read(cx);
        let row = state.rows().get(index).cloned();
        let writing = (index == state.rows().len()).then(|| state.writing().map(str::to_owned)).flatten();
        match (row, writing) {
            (Some(Row::User(said)), _) => {
                let bubble = div()
                    .max_w(relative(0.85))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(cx.theme().secondary)
                    .text_color(cx.theme().secondary_foreground)
                    .debug_selector(move || format!("said-{index}"));
                let label = format!("You: {said}");
                let text = SelectableText::new(("user", index), said).in_paint_order();
                article(index, label).flex().justify_end().child(bubble.child(text)).into_any_element()
            }
            (Some(Row::Say(said)), _) => {
                let text = self.text(index, &said, window, cx);
                article(index, "Answer".into()).child(markdown(&text, &self.extensions)).into_any_element()
            }
            (Some(Row::Actions { count, failed, tool, detail, .. }), _) => {
                let command = format!("{tool} {}", detail.replace('\n', " "));
                let mut counts = String::new();
                if count > 1 {
                    counts += &format!(" · {count} actions");
                }
                if failed > 0 {
                    counts += &format!(" · {failed} failed");
                }
                let color = if failed > 0 { cx.theme().danger } else { cx.theme().muted_foreground };
                // one line: a long command is cut, what follows it is not
                article(index, format!("{command}{counts}"))
                    .flex()
                    .text_sm()
                    .text_color(color)
                    .child(div().min_w_0().truncate().child(command))
                    .children((!counts.is_empty()).then(|| div().flex_shrink_0().pl_1().debug_selector(move || format!("counts-{index}")).child(counts.trim_start().to_owned())))
                    .into_any_element()
            }
            (Some(Row::Error(message)), _) => {
                let said = format!("Error: {message}");
                let text = SelectableText::new(("error", index), said.clone()).in_paint_order();
                article(index, said).pl_3().border_l_2().border_color(cx.theme().danger).child(text).into_any_element()
            }
            (None, Some(now)) => {
                let text = match &self.writing {
                    Some(text) => text.clone(),
                    None => self.writing.insert(self.state(&now, window, cx)).clone(),
                };
                article(index, "Answer being written".into()).debug_selector(|| "writing".into()).child(markdown(&text, &self.extensions)).into_any_element()
            }
            (None, None) => Empty.into_any_element(),
        }
    }
}

/// A row, told as one to a screen reader.
fn article(index: usize, label: String) -> Stateful<Div> {
    div().id(("row", index)).role(Role::Article).aria_label(label).w_full().debug_selector(move || format!("row-{index}"))
}

/// Raw HTML is shown as the text it is, as the page does; a block nested too deep is shown as written.
fn extensions() -> MarkdownExtensions {
    MarkdownExtensions::default()
        .raw_html(false)
        // the view takes it in its selection, in its place among the other blocks
        .block_parser(|node, cx| deeper_than(node, MAX_NESTING).then(|| MarkdownNode::new(AS_WRITTEN, ()).text(cx.node_source(node).unwrap_or_default().to_owned())))
        .block_renderer(AS_WRITTEN, |node, _, _| div().w_full().child(node.as_text().to_owned()))
}

/// Whether Markdown's tree goes on more than `levels` under this node. Never calls itself more than that.
fn deeper_than(node: &markdown_ast::Node, levels: usize) -> bool {
    node.children().is_some_and(|children| levels == 0 || children.iter().any(|child| deeper_than(child, levels - 1)))
}

/// The text handed to the library: the message, or for one nested far too deep the same in a code block, which is
/// not read as Markdown.
fn readable(source: &str) -> Cow<'_, str> {
    if !far_too_deep(source) {
        return source.into();
    }
    let fence = "~".repeat(3 + source.split(|c| c != '~').map(str::len).max().unwrap_or(0));
    format!("{fence}\n{source}\n{fence}").into()
}

/// Counts what could open a level: marks and indentation at the start of a line, footnote marks, and emphasis left
/// open in a paragraph. Rough on purpose, the tree is measured properly afterwards.
fn far_too_deep(text: &str) -> bool {
    let mut open = 0_usize;
    text.lines().any(|line| {
        if line.trim().is_empty() {
            open = 0;
        }
        let marks = &line[..line.len() - line.trim_start_matches(|c: char| " \t>-+*.)".contains(c) || c.is_ascii_digit()).len()];
        let quotes = marks.matches('>').count();
        // a quote takes one character a level, a list at least two
        let blocks = quotes + (marks.len() - quotes) / 2 + line.matches("[^").count();
        let mut deepest = open;
        let (mut before, mut chars) = (' ', line.chars().peekable());
        while let Some(c) = chars.next() {
            if matches!(c, '*' | '_' | '~') {
                while chars.next_if_eq(&c).is_some() {}
                let after = chars.peek().copied().unwrap_or(' ');
                let opens = !after.is_whitespace() && !before.is_alphanumeric();
                let closes = !before.is_whitespace() && !after.is_alphanumeric();
                if opens && !closes {
                    open += 1;
                    deepest = deepest.max(open);
                } else if closes && !opens {
                    open = open.saturating_sub(1);
                }
            }
            before = c;
        }
        blocks + deepest > FAR_TOO_DEEP
    })
}

fn markdown(text: &Entity<TextViewState>, extensions: &MarkdownExtensions) -> TextView {
    TextView::new(text).selectable(true).markdown_extensions(extensions.clone()).on_link_click(|url, click, _, cx| {
        // a message is not trusted with more than the browser: no file, no other application
        let web = url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
        if web && !click.is_right_click() {
            cx.open_url(url);
        }
    })
}

impl Render for Feed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frame += 1;
        let feed = cx.weak_entity();
        let list = MessageScroller::new("conversation", self.scroller.clone(), move |index, window, cx| {
            feed.update(cx, |feed, cx| feed.row(index, window, cx)).unwrap_or_else(|_| Empty.into_any_element())
        });
        v_flex().size_full().track_focus(&self.focus).child(list)
    }
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::Feed;
    use crate::window::{Changed, Model};
    use atrium_core::state::{State, parse};
    use gpui_kit::base::Root;
    use gpui_kit::component::input::{Textarea, TextareaState};
    use gpui_kit::component::v_flex;
    use gpui_kit::{AppContext, Bounds, ClipboardItem, Entity, Modifiers, MouseButton, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size};
    use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window, div};
    use serde_json::{Value, json};

    /// The conversation of session "a", with `events` as its log, in a window of 800 by 600.
    fn window(cx: &mut TestAppContext, events: Vec<Value>) -> (Model, Entity<Feed>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let model = cx.new(|_| State::default());
        let mut feed = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Feed::new(model.clone(), window, cx));
            feed = Some(view.clone());
            Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        let session = |id: &str| json!({ "id": id, "name": id, "title": "Work", "state": "wait" });
        server(&model, cx, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        server(&model, cx, log("a", events));
        (model, feed.expect("a feed"), cx)
    }

    fn log(id: &str, events: Vec<Value>) -> Value {
        let events: Vec<Value> = events.into_iter().enumerate().map(|(i, ev)| json!({ "seq": i + 1, "ev": ev })).collect();
        json!({ "t": "log", "sessionId": id, "events": events })
    }

    fn say(text: &str) -> Value {
        json!({ "k": "say", "who": "chef", "text": text })
    }

    fn start(text: &str) -> Value {
        json!({ "k": "start", "text": text })
    }

    fn long(rows: usize) -> Vec<Value> {
        (0..rows).map(|i| say(&format!("## Part {i}\n\n- one\n- two"))).collect()
    }

    /// What the window does with a message, then the frames that follow it.
    fn server(model: &Model, cx: &mut VisualTestContext, message: Value) {
        cx.update(|_, cx| {
            model.update(cx, |state, cx| {
                for change in state.apply(parse(&message.to_string()).expect("a message")).changes {
                    cx.emit(Changed(change));
                }
            });
        });
        draw(cx);
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.run_until_parked();
    }

    fn partial(model: &Model, cx: &mut VisualTestContext, text: &str) {
        server(model, cx, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": text }));
    }

    fn live(model: &Model, cx: &mut VisualTestContext, seq: usize, ev: Value) {
        server(model, cx, json!({ "t": "ev", "sessionId": "a", "seq": seq, "ev": ev }));
    }

    fn texts(feed: &Entity<Feed>, cx: &mut VisualTestContext) -> usize {
        feed.read_with(cx, |feed, _| feed.texts.len() + usize::from(feed.writing.is_some()))
    }

    fn bounds(cx: &mut VisualTestContext, row: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(row).unwrap_or_else(|| panic!("{row} is not drawn"))
    }

    fn wheel(cx: &mut VisualTestContext, up: f32) {
        cx.simulate_event(ScrollEvent { position: point(px(400.), px(300.)), delta: ScrollDelta::Pixels(point(px(0.), px(up))), ..Default::default() });
        draw(cx);
    }

    /// Drags from the first character of one text to the last of another, then copies.
    fn copy(cx: &mut VisualTestContext, from_text: &'static str, to_text: &'static str) -> String {
        // a user message is in a bubble: its text starts inside its padding
        let inset = |id: &str| if id.starts_with("said") { point(px(13.), px(10.)) } else { point(px(1.), px(2.)) };
        let (start, end) = (bounds(cx, from_text).origin + inset(from_text), bounds(cx, to_text).bottom_right() - inset(to_text));
        // a drag passes over the text on its way, which a selection needs: blank margins alone take nothing
        let over = point(start.x + px(30.), bounds(cx, to_text).center().y);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        for to in [over, end] {
            cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        }
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        draw(cx);
        cx.simulate_keystrokes("cmd-c");
        cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
    }

    #[gpui_kit::test]
    fn only_the_rows_in_view_have_a_text_state(cx: &mut TestAppContext) {
        let (_, feed, cx) = window(cx, long(500));
        assert!((1..40).contains(&texts(&feed, cx)), "{}", texts(&feed, cx));
        // and after going through a good part of the conversation
        for _ in 0..80 {
            wheel(cx, 400.);
        }
        assert!((1..40).contains(&texts(&feed, cx)), "{}", texts(&feed, cx));
    }

    #[gpui_kit::test]
    fn text_streamed_in_two_hundred_pieces_keeps_the_end_in_view(cx: &mut TestAppContext) {
        let (model, feed, cx) = window(cx, long(30));
        let mut text = String::new();
        for i in 0..200 {
            text.push_str(if i % 10 == 9 { "word\n\n" } else { "word " });
            partial(&model, cx, &text);
        }
        let end = bounds(cx, "writing");
        assert!(end.bottom() <= px(600.) && end.bottom() > px(500.), "{end:?}");
        assert!(feed.read_with(cx, |feed, cx| feed.scroller.read(cx).is_following_tail()));

        let written = feed.read_with(cx, |feed, _| feed.writing.clone()).expect("a text being written");
        live(&model, cx, 31, say(&text));
        assert!(cx.debug_bounds("writing").is_none());
        assert!(bounds(cx, "row-30").bottom() <= px(600.));
        // the message keeps its text state: nothing blinks, a selection stays
        assert!(feed.read_with(cx, |feed, _| feed.writing.is_none() && feed.texts.values().any(|(text, _)| *text == written)));
    }

    #[gpui_kit::test]
    fn scrolled_up_the_view_stays_while_text_comes(cx: &mut TestAppContext) {
        let (model, feed, cx) = window(cx, long(30));
        partial(&model, cx, "first");
        wheel(cx, 700.);
        let top = |cx: &mut VisualTestContext| feed.read_with(cx, |feed, cx| feed.scroller.read(cx).logical_scroll_top());
        let before = top(cx);
        let row: &'static str = format!("row-{}", before.item_ix).leak();
        let at = bounds(cx, row);
        let mut text = String::from("first");
        for _ in 0..50 {
            text.push_str(" and more\n\nand more");
            partial(&model, cx, &text);
        }
        live(&model, cx, 31, say(&text));
        assert_eq!((top(cx).item_ix, top(cx).offset_in_item), (before.item_ix, before.offset_in_item));
        assert_eq!(bounds(cx, row), at);
    }

    #[gpui_kit::test]
    fn the_users_new_message_brings_the_view_to_the_end(cx: &mut TestAppContext) {
        let (model, feed, cx) = window(cx, long(30));
        wheel(cx, 700.);
        live(&model, cx, 31, start("sent from up here"));
        assert!(feed.read_with(cx, |feed, cx| feed.scroller.read(cx).is_following_tail()));
        assert!(bounds(cx, "said-30").bottom() <= px(600.));
    }

    #[gpui_kit::test]
    fn reading_the_start_of_a_message_being_written_it_grows_below(cx: &mut TestAppContext) {
        let (model, feed, cx) = window(cx, long(3));
        let mut text = "line\n\n".repeat(60);
        partial(&model, cx, &text);
        wheel(cx, 800.);
        let top = |cx: &mut VisualTestContext| feed.read_with(cx, |feed, cx| feed.scroller.read(cx).logical_scroll_top());
        let before = top(cx);
        assert_eq!(before.item_ix, 3, "the message being written is at the top");
        for _ in 0..20 {
            text.push_str("more\n\n");
            partial(&model, cx, &text);
        }
        assert_eq!((top(cx).item_ix, top(cx).offset_in_item), (3, before.offset_in_item));
        live(&model, cx, 4, say(&text));
        assert_eq!((top(cx).item_ix, top(cx).offset_in_item), (3, before.offset_in_item));
    }

    #[gpui_kit::test]
    fn a_button_brings_back_to_the_end(cx: &mut TestAppContext) {
        let (_, feed, cx) = window(cx, long(30));
        wheel(cx, 900.);
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        draw(cx);
        assert!(!feed.read_with(cx, |feed, cx| feed.scroller.read(cx).is_following_tail()));
        // at the middle of the foot of the conversation
        cx.simulate_click(point(px(400.), px(576.)), Modifiers::default());
        draw(cx);
        assert!(feed.read_with(cx, |feed, cx| feed.scroller.read(cx).is_following_tail()));
    }

    #[gpui_kit::test]
    fn the_scrollbar_counts_the_rows_never_drawn(cx: &mut TestAppContext) {
        let (_, feed, cx) = window(cx, long(500));
        // the thumb dragged half way up lands half way up the conversation, not among the rows drawn so far
        cx.simulate_mouse_down(point(px(795.), px(590.)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(px(795.), px(300.)), Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(point(px(795.), px(300.)), MouseButton::Left, Modifiers::default());
        draw(cx);
        let top = feed.read_with(cx, |feed, cx| feed.scroller.read(cx).logical_scroll_top().item_ix);
        assert!((100..400).contains(&top), "{top}");
    }

    #[gpui_kit::test]
    fn another_conversation_is_shown_from_its_end(cx: &mut TestAppContext) {
        let (model, feed, cx) = window(cx, long(40));
        wheel(cx, 900.);
        let old: Vec<_> = feed.read_with(cx, |feed, _| feed.texts.values().map(|(text, _)| text.downgrade()).collect());
        cx.update(|_, cx| {
            model.update(cx, |state, cx| {
                for change in state.open("b").changes {
                    cx.emit(Changed(change));
                }
            });
        });
        draw(cx);
        assert_eq!(texts(&feed, cx), 0);
        assert!(old.iter().all(|text| text.upgrade().is_none()), "the states left behind are dropped");
        server(&model, cx, log("b", vec![start("hello"), say("there")]));
        assert_eq!(feed.read_with(cx, |feed, cx| feed.scroller.read(cx).item_count()), 2);
        assert_eq!(texts(&feed, cx), 1);
    }

    #[gpui_kit::test]
    fn selected_text_is_copied_as_it_reads(cx: &mut TestAppContext) {
        let (_, _, cx) = window(cx, vec![say("Hello **bold** world"), start("what *I* asked"), say("```rust\nfn main() {\n    let x = 1;\n}\n```")]);
        assert_eq!(copy(cx, "row-0", "row-0"), "Hello bold world");
        assert_eq!(copy(cx, "said-1", "said-1"), "what *I* asked");
        assert_eq!(copy(cx, "row-2", "row-2"), "fn main() {\n    let x = 1;\n}");
    }

    #[gpui_kit::test]
    fn a_selection_goes_across_messages(cx: &mut TestAppContext) {
        let (_, _, cx) = window(cx, vec![say("first answer"), start("then me"), say("last answer")]);
        // a Markdown message ends its paragraph, hence the empty line after it
        assert_eq!(copy(cx, "row-0", "row-2"), "first answer\n\nthen me\nlast answer");
    }

    #[gpui_kit::test]
    fn a_selection_stays_on_a_message_while_it_is_written(cx: &mut TestAppContext) {
        let (model, _, cx) = window(cx, vec![start("go")]);
        partial(&model, cx, "Keep these words.");
        assert_eq!(copy(cx, "writing", "writing"), "Keep these words.");
        let again = |cx: &mut VisualTestContext| {
            cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
            cx.simulate_keystrokes("cmd-c");
            cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
        };
        partial(&model, cx, "Keep these words.\n\nAnd more.");
        assert_eq!(again(cx), "Keep these words.");
        live(&model, cx, 2, say("Keep these words.\n\nAnd more. Done."));
        assert_eq!(again(cx), "Keep these words.");
    }

    #[gpui_kit::test]
    fn a_long_command_is_cut_and_its_counts_are_not(cx: &mut TestAppContext) {
        let act = |id: &str| json!({ "k": "act", "who": "chef", "id": id, "tool": "Bash", "detail": "npm test --reporter=verbose ".repeat(20) });
        let (_, _, cx) = window(cx, vec![act("1"), act("2"), json!({ "k": "act_done", "who": "chef", "id": "2", "ok": false })]);
        let (row, counts) = (bounds(cx, "row-0"), bounds(cx, "counts-0"));
        assert!(row.size.height < px(30.), "one line: {row:?}");
        assert!(counts.size.width > px(50.) && counts.right() <= row.right(), "{counts:?} in {row:?}");
    }

    #[gpui_kit::test]
    fn words_between_angle_brackets_are_shown_as_written(cx: &mut TestAppContext) {
        let words = "Press <Enter> to get a Vec<String> and if a<b then c>d done";
        let tags = "<system-reminder>\nkeep me\n</system-reminder>";
        let (model, _, cx) = window(cx, vec![say(words), say(tags)]);
        assert_eq!(copy(cx, "row-0", "row-0"), words);
        // its lines flow as a paragraph's do, as on the page
        assert_eq!(copy(cx, "row-1", "row-1"), tags.replace('\n', " "));
        partial(&model, cx, words);
        assert_eq!(copy(cx, "writing", "writing"), words);
    }

    /// Each of these ends the program when it is turned into views as it is.
    #[gpui_kit::test]
    fn text_nested_too_deep_to_draw_is_shown_as_written(cx: &mut TestAppContext) {
        let quotes = format!("{}deepest words", "> ".repeat(2000));
        let lists: String = (0..800).map(|i| format!("{}- {i}\n", "  ".repeat(i))).collect();
        let bold = format!("{}x{}", "**a ~~b ".repeat(300), " c~~ d**".repeat(300));
        let tags = format!("{}x", "<ul><li>".repeat(2000));
        let (model, _, cx) = window(cx, vec![say(&lists), say(&bold), say(&tags), say(&quotes)]);
        cx.simulate_accessibility_activation();
        partial(&model, cx, &quotes);
        assert!(cx.debug_bounds("writing").is_some());
        live(&model, cx, 5, say(&quotes));
        let tree = cx.update(|window, _| window.debug_a11y_tree_json()).expect("an accessibility tree");
        assert!(tree.contains("deepest words"), "{tree}");
    }

    /// These end the program while the library still reads them.
    #[gpui_kit::test]
    fn text_nested_far_past_any_message_is_not_read_as_markdown(cx: &mut TestAppContext) {
        let deep = [
            format!("{}x", "> ".repeat(5000)),
            format!("{}x", "1. - ".repeat(3000)),
            format!("{}x{}", "**a ~~b ".repeat(3000), " c~~ d**".repeat(3000)),
            format!("{}x", "[^a]: ".repeat(5000)),
        ];
        let (model, _, cx) = window(cx, deep.iter().map(|text| say(text)).collect());
        for text in &deep {
            partial(&model, cx, text);
        }
        live(&model, cx, 5, say(&deep[0]));
        assert!(cx.debug_bounds("row-4").is_some());
    }

    #[gpui_kit::test]
    fn a_block_shown_as_written_copies_as_it_reads(cx: &mut TestAppContext) {
        let deep = format!("{}deep\nlast words", "> ".repeat(60));
        let (_, _, cx) = window(cx, vec![say(&format!("before\n\n{deep}"))]);
        assert_eq!(copy(cx, "row-0", "row-0"), format!("before\n{deep}"));
    }

    #[gpui_kit::test]
    fn what_nests_as_messages_do_stays_formatted(cx: &mut TestAppContext) {
        let nested: String = (0..8).map(|i| format!("{}- level **{i}**\n", "  ".repeat(i))).collect();
        let code = format!("```\n{}> <div> **x**\n```", " ".repeat(200));
        let (_, _, cx) = window(cx, vec![say(&nested), say(&code)]);
        assert!(!copy(cx, "row-0", "row-0").contains('*'), "a nested list is still a list");
        assert_eq!(copy(cx, "row-1", "row-1"), format!("{}> <div> **x**", " ".repeat(200)).trim());
    }

    #[gpui_kit::test]
    fn messages_finished_out_of_view_leave_the_states_capped(cx: &mut TestAppContext) {
        let (model, feed, cx) = window(cx, long(40));
        wheel(cx, 900.);
        for i in 0..50 {
            partial(&model, cx, "more");
            live(&model, cx, 41 + i, say("more words"));
        }
        assert!(texts(&feed, cx) <= super::KEPT, "{}", texts(&feed, cx));
    }

    #[gpui_kit::test]
    fn the_accessibility_tree_holds_the_words_of_what_is_shown(cx: &mut TestAppContext) {
        let events = vec![
            start("please look at the gate"),
            json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "npm test" }),
            say("## A title\n\nThe **gate** is open."),
            json!({ "k": "error", "message": "the line was cut" }),
        ];
        let (model, _, cx) = window(cx, events);
        cx.simulate_accessibility_activation();
        partial(&model, cx, "Still writing this");
        let tree = cx.update(|window, _| window.debug_a11y_tree_json()).expect("an accessibility tree");
        for words in ["please look at the gate", "Bash npm test", "A title", "The gate is open.", "the line was cut", "Still writing this"] {
            assert!(tree.contains(words), "{words} is not in {tree}");
        }
        assert!(!tree.contains("**gate**"), "{tree}");
    }

    #[gpui_kit::test]
    fn only_web_links_open(cx: &mut TestAppContext) {
        let links = ["file:///etc/hosts", "javascript:alert(1)", "vscode://open", "/relative", "https://example.com/a", "HTTP://example.com/b"];
        let (_, _, cx) = window(cx, links.iter().map(|url| say(&format!("[go]({url})"))).collect());
        for (i, url) in links.iter().enumerate() {
            let row = bounds(cx, format!("row-{i}").leak());
            cx.simulate_click(row.origin + point(px(5.), px(10.)), Modifiers::default());
            draw(cx);
            // the first four open nothing
            assert_eq!(cx.opened_url().as_deref(), (i >= 4).then_some(*url), "{url}");
        }
    }

    /// The window has a message box beside the conversation, which keeps the focus after typing.
    struct WithBox {
        feed: Entity<Feed>,
        input: Entity<TextareaState>,
    }

    impl Render for WithBox {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            v_flex().size_full().child(div().flex_1().min_h_0().child(self.feed.clone())).child(Textarea::new(&self.input))
        }
    }

    #[gpui_kit::test]
    fn copy_works_after_typing_in_the_message_box(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let model = cx.new(|_| State::default());
        let (_, cx) = cx.add_window_view(|window, cx| {
            let feed = cx.new(|cx| Feed::new(model.clone(), window, cx));
            let input = cx.new(|cx| TextareaState::new(window, cx));
            input.update(cx, |input, cx| input.focus(window, cx));
            let view = cx.new(|_| WithBox { feed, input });
            Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        server(&model, cx, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "a", "state": "wait" }] }));
        server(&model, cx, log("a", vec![start("my own words"), say("the answer"), json!({ "k": "error", "message": "cut" })]));
        // typed and left selected: the conversation's selection is the later one, it is what Cmd+C takes
        cx.simulate_input("half a message");
        cx.simulate_keystrokes("cmd-a");
        assert_eq!(copy(cx, "said-0", "said-0"), "my own words");
        assert_eq!(copy(cx, "row-2", "row-2"), "Error: cut");
        assert_eq!(copy(cx, "row-1", "row-1"), "the answer");
    }
}
