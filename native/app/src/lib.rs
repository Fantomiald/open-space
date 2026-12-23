//! The Atrium screen drawn with Rune.

//! What is not drawing is in `atrium_core`. Here: what the whole screen keeps, how news reaches it, and where each
//! place plugs in. A place is one file: it draws itself, and may listen to what changes.

pub mod composer;
pub mod feed;
pub mod list;
pub mod modview;
pub mod parts;

use std::sync::mpsc::{Receiver, Sender};

use atrium_core::Part;
use atrium_core::link::{Link, News, Outbox};
use atrium_core::state::{Change, Effects, State};
use futures::channel::mpsc::UnboundedReceiver;
use rune::tok::{self, type_};
use rune::{App, AppSpec, Color, Cx, El, Ime, Tx, Waker, col, el, row, text};

use crate::composer::Composer;
use crate::feed::Feed;
use crate::list::List;
use crate::modview::ModView;
use crate::parts::{diff::Diff, graph::Graph, picture::Picture, terminal::Terminal};

/// A piece of the screen. It keeps what is its own in itself, a field of `Atrium`, and reads the rest there.
pub trait Place {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El;
    /// The state changed.
    fn changed(_: &mut Atrium, _: &Change, _: &mut Tx) {}
    /// A message of the server the state does not read, as it came.
    fn heard(_: &mut Atrium, _: &str, _: &mut Tx) {}
    /// Once a frame, and after `Atrium::waker` was called: true when what is shown changed.
    fn poll(_: &mut Atrium, _: f64, _: &mut Tx) -> bool {
        false
    }
}

struct Hooks {
    changed: fn(&mut Atrium, &Change, &mut Tx),
    heard: fn(&mut Atrium, &str, &mut Tx),
    poll: fn(&mut Atrium, f64, &mut Tx) -> bool,
}

const fn hooks<P: Place>() -> Hooks {
    Hooks { changed: P::changed, heard: P::heard, poll: P::poll }
}

const PLACES: [Hooks; 8] = [hooks::<List>(), hooks::<Feed>(), hooks::<Composer>(), hooks::<ModView>(), hooks::<Graph>(), hooks::<Terminal>(), hooks::<Picture>(), hooks::<Diff>()];

pub struct Atrium {
    pub state: State,
    pub outbox: Outbox,
    /// the pair link, for what is fetched over HTTP; none in most tests
    pub link: Option<Link>,
    /// `--part`: shown alone
    pub part: Option<Part>,
    /// the server has spoken, and is still there
    pub connected: bool,
    /// draws the next frame, from any thread: set once the app runs
    pub waker: Option<Waker>,
    news: Option<UnboundedReceiver<News>>,
    queue: Sender<News>,
    inbox: Receiver<News>,
    pub list: List,
    pub feed: Feed,
    pub composer: Composer,
    pub modview: ModView,
    pub graph: Graph,
    pub terminal: Terminal,
    pub picture: Picture,
    pub diff: Diff,
}

impl Atrium {
    pub fn new(outbox: Outbox, news: UnboundedReceiver<News>, link: Option<Link>, part: Option<Part>) -> Self {
        let (queue, inbox) = std::sync::mpsc::channel();
        Self {
            state: State::default(),
            outbox,
            link,
            part,
            connected: false,
            waker: None,
            news: Some(news),
            queue,
            inbox,
            list: Default::default(),
            feed: Default::default(),
            composer: Default::default(),
            modview: Default::default(),
            graph: Default::default(),
            terminal: Default::default(),
            picture: Default::default(),
            diff: Default::default(),
        }
    }

    /// Shows the conversation of a session.
    pub fn open(&mut self, id: &str, tx: &mut Tx) {
        let effects = self.state.open(id);
        self.apply(effects, tx);
    }

    /// Tells the places what changed and asks the server for what is missing.
    fn apply(&mut self, effects: Effects, tx: &mut Tx) {
        for change in &effects.changes {
            for place in &PLACES {
                (place.changed)(self, change, tx);
            }
        }
        self.outbox.ask(effects.ask);
    }

    fn hear(&mut self, news: News, tx: &mut Tx) {
        match news {
            News::Message(message) => {
                self.connected = true;
                let effects = self.state.apply(*message);
                self.apply(effects, tx);
            }
            News::Gone => {
                self.connected = false;
                let effects = self.state.lost();
                self.apply(effects, tx);
            }
            News::Other(text) => {
                for place in &PLACES {
                    (place.heard)(self, &text, tx);
                }
            }
        }
    }
}

/// The app on a window: what `main` and the tests start.
pub fn app(atrium: Atrium) -> App<Atrium> {
    let mut spec = AppSpec::<Atrium>::without_init("Atrium", (1200., 800.), view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.on_key = Some(feed::key);
    spec.with_state(atrium).on_ime(composed)
}

/// What an input method composes: the window has one hook, the part that has the keyboard takes it.
fn composed(app: &mut Atrium, ime: &Ime, tx: &mut Tx) -> bool {
    parts::terminal::ime(app, ime, tx) || Picture::ime(app, ime, tx)
}

/// A paste no text field took: for the part that is shown.
fn pasted(app: &mut Atrium, words: &str, tx: &mut Tx) {
    match app.part {
        Some(Part::Terminal) => parts::terminal::pasted(app, words, tx),
        Some(Part::Picture) => Picture::paste(app, words, tx),
        _ => {}
    }
}

fn setup(app: &mut Atrium, waker: Waker) {
    app.waker = Some(waker.clone());
    if let Some(news) = app.news.take() {
        pump(news, app.queue.clone(), waker);
    }
}

/// Brings the news to the frame: queued for `poll`, and the window woken.
fn pump(news: UnboundedReceiver<News>, queue: Sender<News>, waker: Waker) {
    std::thread::spawn(move || {
        for one in futures::executor::block_on_stream(news) {
            if queue.send(one).is_err() {
                return;
            }
            waker();
        }
    });
}

fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(one) = app.inbox.try_recv() {
        app.hear(one, tx);
        changed = true;
    }
    for place in &PLACES {
        changed |= (place.poll)(app, now, tx);
    }
    changed
}

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let t = tok::theme(cx.system_dark());
    let body = match app.part {
        Some(part) => parts::view(part, app, cx),
        None => row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(col().w(280.0).h_full().child(List::view(app, cx)))
            .child(el().w(1.0).h_full().fill(t.separator))
            .child(col().grow(1.0).min_w(0.0).h_full().child(col().w_full().grow(1.0).min_h(0.0).child(Feed::view(app, cx))).child(Composer::view(app, cx)))
            .child(el().w(1.0).h_full().fill(t.separator))
            .child(col().w(320.0).h_full().child(ModView::view(app, cx))),
    };
    // a paste with no text field focused is heard by the root only
    col().w_full().h_full().fill(t.bg).on_paste(pasted).child(connection(app, cx)).child(body)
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

/// A place that is not written yet: its name, where it will be.
pub(crate) fn nothing(key: &'static str, label: &'static str, cx: &mut Cx<Atrium>) -> El {
    let t = tok::theme(cx.system_dark());
    col().key(key).role("region").label(label).w_full().padding(12.0).child(text(format!("{label}: nothing yet")).font(type_::BODY).color(t.text_secondary))
}

#[cfg(test)]
mod tests {
    use super::{Atrium, app};
    use atrium_core::Part;
    use atrium_core::link::{self, Link, News};
    use atrium_core::state;
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use rune::{Env, Runtime};
    use serde_json::json;
    use std::time::{Duration, Instant};

    /// The window on news the test gives, with a server that is not there behind the way out.
    fn window(part: Option<Part>) -> (Runtime<Atrium>, UnboundedSender<News>) {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (send, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, part)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        (rt, send)
    }

    fn message(value: serde_json::Value) -> News {
        News::Message(Box::new(state::parse(&value.to_string()).expect("a message")))
    }

    /// Frames until the accessibility tree says `words`: news comes from a thread of its own.
    fn says(rt: &mut Runtime<Atrium>, words: &str) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            rt.frame(1.0 / 60.0);
            let tree = rt.accessibility_json().to_string();
            if tree.contains(words) {
                return;
            }
            assert!(Instant::now() < until, "{words:?} is not said: {tree}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_window_has_four_places() {
        let (rt, _send) = window(None);
        // left, top, right, bottom
        let [list, feed, composer, panel] = ["list", "conversation", "composer", "mod"].map(|place| {
            let [x, y, w, h] = rt.presented(place).expect(place).0;
            [x, y, x + w, y + h]
        });
        assert!(list[2] <= feed[0] && feed[2] <= panel[0], "side by side: {list:?} {feed:?} {panel:?}");
        assert!(composer[1] < 800.0 && feed[3] <= composer[1], "the box under the conversation: {feed:?} {composer:?}");
        assert!(feed[3] - feed[1] > 500.0, "the conversation has the room: {feed:?}");
    }

    #[test]
    fn a_line_says_whether_the_server_is_there() {
        let (mut rt, send) = window(None);
        says(&mut rt, "Connecting to the server");
        send.unbounded_send(message(json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }] }))).unwrap();
        says(&mut rt, "connected");
        assert_eq!(rt.state.state.opened(), Some("a"), "the first session is opened");
        send.unbounded_send(News::Gone).unwrap();
        says(&mut rt, "The Atrium server is gone. Trying again.");
        send.unbounded_send(message(json!({ "t": "hello", "sessions": [] }))).unwrap();
        says(&mut rt, "connected");
    }

    #[test]
    fn a_part_is_shown_alone() {
        for (part, name) in [(Part::Graph, "graph"), (Part::Terminal, "terminal"), (Part::Picture, "picture"), (Part::Diff, "diff")] {
            let (rt, _send) = window(Some(part));
            assert!(rt.find(name).is_some(), "{name}");
            assert!(rt.find("list").is_none() && rt.find("composer").is_none());
        }
    }
}
