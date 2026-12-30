//! What dictation asks the server: the words of a piece of speech (`POST /transcribe`), and its model
//! (`/dictation/model`, src/state/dictation-model.ts).

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use rune::Waker;
use serde_json::Value;
use snowkite_core::net::link::Link;
use snowkite_core::rules::dictation::{DictationModel, speech_type};
use snowkite_core::state::thread::dictation::Speech;
use ureq::Agent;

/// Longer than the server gives its own model (server/drivers/src/dictation/mod.rs): 60 s to start, 120 s to hear.
const HEARD: Duration = Duration::from_secs(200);
const ANSWERED: Duration = Duration::from_secs(20);
/// How often an install under way is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(500);

#[derive(Debug, PartialEq)]
pub enum Reply {
    Text(String),
    /// the model is not installed any more
    Gone,
    /// no server, or it could not: the speech may be sent again
    Failed,
}

/// What is asked of the model. Each one says how it is then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Read,
    /// in a moment
    ReadAgain,
    Install,
    Cancel,
}

/// On a thread of its own. Dropping what is given back gives the answer up.
fn later<T: Send + 'static>(waker: Option<Waker>, call: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (answer, waiting) = channel();
    std::thread::spawn(move || {
        if answer.send(call()).is_ok()
            && let Some(wake) = waker
        {
            wake();
        }
    });
    waiting
}

pub fn hear(link: Option<Link>, speech: Speech, rate: u32, waker: Option<Waker>) -> Receiver<Reply> {
    later(waker, move || {
        let sound: Vec<u8> = speech.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        link.and_then(|link| words(&link, &sound, rate)).unwrap_or(Reply::Failed)
    })
}

/// None when the server did not answer.
pub fn model(link: Option<Link>, ask: Ask, waker: Option<Waker>) -> Receiver<Option<DictationModel>> {
    later(waker, move || {
        if ask == Ask::ReadAgain {
            std::thread::sleep(LOOK_AGAIN);
        }
        let link = link?;
        match ask {
            Ask::Read | Ask::ReadAgain => {}
            Ask::Install => return said(&link, "POST"),
            // it stops a moment after it is told to
            Ask::Cancel => drop(said(&link, "DELETE")),
        }
        said(&link, "GET")
    })
}

/// The model takes a moment to start: it does so while the user speaks.
pub fn warm(link: Option<Link>) {
    std::thread::spawn(move || link.and_then(|link| call(&link, "POST", "/dictation/warm", None, ANSWERED)));
}

fn said(link: &Link, method: &str) -> Option<DictationModel> {
    let (status, body) = call(link, method, "/dictation/model", None, ANSWERED)?;
    if status == 200 { serde_json::from_slice(&body).ok() } else { None }
}

fn words(link: &Link, sound: &[u8], rate: u32) -> Option<Reply> {
    let (status, body) = call(link, "POST", "/transcribe", Some((&speech_type(rate), sound)), HEARD)?;
    match status {
        200 => serde_json::from_slice::<Value>(&body).ok()?["text"].as_str().map(|text| Reply::Text(text.to_owned())),
        503 => Some(Reply::Gone),
        _ => None,
    }
}

fn call(link: &Link, method: &str, path: &str, sound: Option<(&str, &[u8])>, answered: Duration) -> Option<(u16, Vec<u8>)> {
    let cookie = link.cookie().ok()?;
    // never through a proxy of the environment, nor to where a redirect says: the cookie goes to the server only
    let config = Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(answered));
    let agent = link.agent(config.build());
    let request = ureq::http::Request::builder().method(method).uri(link.url(path)).header("Cookie", cookie).header("Origin", link.url(""));
    let mut response = match sound {
        Some((kind, sound)) => agent.run(request.header("Content-Type", kind).body(sound).ok()?),
        // `()` would go as an empty body in chunks, which a server that answers at once may leave unread
        None if method == "POST" => agent.run(request.body(&[] as &[u8]).ok()?),
        None => agent.run(request.body(()).ok()?),
    }
    .ok()?;
    Some((response.status().as_u16(), response.body_mut().read_to_vec().ok()?))
}
