//! The connection of a browser page, over its own WebSocket. No secret is here: the pair link set a cookie, which the
//! browser sends by itself.
#![cfg(target_arch = "wasm32")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::Closure;
use web_sys::{MessageEvent, WebSocket};

use crate::link::{News, Outbox};
use crate::state::{self, Message};

/// How often the connection is looked at, and what is to be sent goes: in ms.
const TICK: i32 = 30;
/// How long after a connection is gone the next one is tried, in ms.
const AGAIN: f64 = 2000.0;

/// Connects to the server the page came from, and again every 2 s once it is gone.
pub fn start() -> (Outbox, UnboundedReceiver<News>) {
    let (queue, outgoing) = std::sync::mpsc::channel::<String>();
    let (news, heard) = unbounded();
    let outbox = Outbox { queue, up: Arc::new(AtomicBool::new(false)) };
    let up = outbox.up.clone();
    let window = web_sys::window().expect("a page");
    let location = window.location();
    let secure = location.protocol().is_ok_and(|protocol| protocol == "https:");
    let url = format!("{}://{}/ws", if secure { "wss" } else { "ws" }, location.host().expect("an address"));
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new({
        let news = news.clone();
        move |event: MessageEvent| {
            let Some(text) = event.data().as_string() else { return };
            let one = match state::parse(&text) {
                Some(Message::Unknown) | None => News::Other(text),
                Some(message) => News::Message(Box::new(message)),
            };
            // nobody listens once the page is closing
            let _ = news.unbounded_send(one);
        }
    });

    // known to be up as soon as it is, before the first message comes: what that one makes the page ask would be refused
    let on_open = Closure::<dyn FnMut()>::new({
        let up = up.clone();
        move || up.store(true, Ordering::SeqCst)
    });

    let mut socket: Option<WebSocket> = None;
    let (mut told, mut next) = (false, 0.0);
    let tick = Closure::<dyn FnMut()>::new(move || match socket.as_ref().map(|socket| (socket, socket.ready_state())) {
        Some((_, WebSocket::CONNECTING)) => {}
        Some((socket, WebSocket::OPEN)) => {
            told = false;
            while let Ok(text) = outgoing.try_recv() {
                // fails only while connecting; a closing socket drops it, and the next look says the server is gone
                let _ = socket.send_with_str(&text);
            }
        }
        Some(_) => {
            up.store(false, Ordering::SeqCst);
            // what was meant for this connection is not for the next one
            while outgoing.try_recv().is_ok() {}
            socket = None;
            next = js_sys::Date::now() + AGAIN;
            if !told {
                told = news.unbounded_send(News::Gone).is_ok();
            }
        }
        // by the clock, not by counting: a page out of sight has its timers slowed down
        None if js_sys::Date::now() >= next => {
            // refused only for an address that is not one, which the next try would not change
            socket = WebSocket::new(&url).ok();
            if let Some(socket) = &socket {
                socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
                socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
            }
            next = js_sys::Date::now() + AGAIN;
        }
        None => {}
    });
    window.set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), TICK).expect("a timer");
    // as long as the page
    tick.forget();
    (outbox, heard)
}
