//! A Discord or a Slack as the tests answer it: nothing leaves the computer.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{MessengerInput, MessengerKind, SessionInfo};

use super::{
    bots::talk::fake::{Rig, rig_out, session, until},
    chat::ChatError,
    outside::{Call, Line, Outside, Reply, Socket},
};

type Answers = Box<dyn Fn(&Call) -> Reply>;

/// What was asked of the app, and the sockets the bot opened, the last one last.
pub struct App {
    pub calls: RefCell<Vec<Call>>,
    pub opened: RefCell<Vec<String>>,
    lines: RefCell<Vec<Line>>,
    answers: Answers,
    /// no socket opens
    pub down: Cell<bool>,
}

pub fn reply(status: u16, body: Value) -> Reply {
    Reply { status, retry_after: None, body: body.to_string().into_bytes() }
}

impl App {
    pub fn new(answers: impl Fn(&Call) -> Reply + 'static) -> Rc<Self> {
        Rc::new(Self { calls: RefCell::default(), opened: RefCell::default(), lines: RefCell::default(), answers: Box::new(answers), down: Cell::new(false) })
    }

    /// Says something on the last socket.
    pub fn tell(&self, message: Value) {
        self.lines.borrow().last().expect("a socket").tell.send(message).expect("the bot listens");
    }

    /// What the bot said on its last socket since last time.
    pub fn said(&self) -> Vec<Value> {
        let mut lines = self.lines.borrow_mut();
        let line = lines.last_mut().expect("a socket");
        std::iter::from_fn(|| line.said.try_recv().ok()).collect()
    }

    /// Waits for the bot to have opened this many sockets.
    pub async fn hears(&self, number: usize) {
        until(|| self.lines.borrow().len() == number).await;
    }

    /// The last socket closed with this code.
    pub fn close(&self, code: u16) {
        let line = self.lines.borrow_mut().pop().expect("a socket");
        line.code.set(code);
        // still counted
        self.lines.borrow_mut().push(Socket::pair().1);
    }

    /// The bodies sent to the addresses that end with `end`.
    pub fn sent(&self, method: &str, end: &str) -> Vec<Value> {
        self.calls.borrow().iter().filter(|call| call.method == method && call.url.ends_with(end)).map(body).collect()
    }

    /// The same, once there are this many.
    pub async fn sends(&self, method: &str, end: &str, number: usize) -> Vec<Value> {
        until(|| self.sent(method, end).len() >= number).await;
        self.sent(method, end)
    }

    /// Whether a text was sent anywhere, in a body or in an address.
    pub fn wrote(&self, part: &str) -> bool {
        self.calls.borrow().iter().any(|call| call.url.contains(part) || String::from_utf8_lossy(&call.body).contains(part))
    }
}

/// JSON, or the fields of a form with those that are JSON read.
fn body(call: &Call) -> Value {
    if let Ok(read) = serde_json::from_slice(&call.body) {
        return read;
    }
    let mut fields = json!({});
    for (name, value) in url::form_urlencoded::parse(&call.body) {
        fields[name.as_ref()] = serde_json::from_str::<Value>(&value).ok().filter(|value| !value.is_number()).unwrap_or_else(|| json!(value));
    }
    fields
}

impl Outside for App {
    fn call(&self, call: Call) -> LocalBoxFuture<'_, Result<Reply, ChatError>> {
        let answer = (self.answers)(&call);
        self.calls.borrow_mut().push(call);
        Box::pin(std::future::ready(Ok(answer)))
    }

    fn open(&self, url: String) -> LocalBoxFuture<'_, Option<Socket>> {
        self.opened.borrow_mut().push(url);
        let socket = (!self.down.get()).then(|| {
            let (socket, line) = Socket::pair();
            self.lines.borrow_mut().push(line);
            socket
        });
        Box::pin(std::future::ready(socket))
    }
}

/// Bots with one added for this app, not linked yet.
pub fn added(app: &Rc<App>, kind: MessengerKind, token: &str, app_token: Option<&str>) -> Rig {
    let rig = rig_out(app.clone());
    let input = MessengerInput {
        kind: Some(kind),
        name: "Phone".to_owned(),
        token: Some(token.to_owned().into()),
        app_token: app_token.map(|token| token.to_owned().into()),
        all_sessions: true,
        mark_relayed: None,
        model: String::new(),
    };
    assert!(rig.bots.save(None, input));
    rig
}

/// A session that waits for a permission, a question or keys.
pub fn waiting(mut wait: Value) -> SessionInfo {
    for (name, value) in [("requestId", json!("r1")), ("who", json!("chef")), ("tool", json!("Bash")), ("detail", json!("")), ("canAlways", json!(false)), ("ts", json!(0))] {
        if wait[name].is_null() {
            wait[name] = value;
        }
    }
    session("s1", "Sova", json!({ "state": "perm", "permissions": [wait] }))
}
