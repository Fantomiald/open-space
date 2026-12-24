//! The sound sent to the server, which transcribes it: `POST /transcribe` (server/http.ts).

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use atrium_core::net::link::Link;
use atrium_core::words::locale;
use rune::Waker;
use serde_json::Value;
use ureq::Agent;

/// Longer than the server gives its own tools (server/voice.ts), 60 s then 180 s.
const ANSWER: Duration = Duration::from_secs(250);

#[derive(Debug, PartialEq)]
pub enum Reply {
    Text(String),
    /// what must be installed first
    Missing(Vec<String>),
    /// no server, or it could not: the sound may be sent again
    Failed,
}

/// On a thread of its own. Dropping what is given back gives the answer up.
pub fn send(link: Option<Link>, sound: Arc<Vec<u8>>, waker: Option<Waker>) -> Receiver<Reply> {
    let (answer, waiting) = channel();
    // the language shown is the one spoken
    let locale = locale();
    std::thread::spawn(move || {
        let reply = link.and_then(|link| post(&link, &sound, locale)).unwrap_or(Reply::Failed);
        if answer.send(reply).is_ok()
            && let Some(wake) = waker
        {
            wake();
        }
    });
    waiting
}

fn post(link: &Link, sound: &[u8], locale: &str) -> Option<Reply> {
    let cookie = link.cookie().ok()?;
    // never through a proxy of the environment, nor to where a redirect says: the cookie goes to the server only
    let config = Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_send_body(Some(Duration::from_secs(120)))
        .timeout_recv_response(Some(ANSWER))
        .timeout_recv_body(Some(Duration::from_secs(120)));
    let request = config.build().new_agent().post(link.url(&format!("/transcribe?locale={locale}")));
    let mut response = request.header("Cookie", cookie).header("Origin", link.url("")).header("Content-Type", "audio/wav").send(sound).ok()?;
    let status = response.status().as_u16();
    let said: Value = serde_json::from_slice(&response.body_mut().read_to_vec().ok()?).ok()?;
    match status {
        200 => Some(Reply::Text(said["text"].as_str()?.to_owned())),
        503 => Some(Reply::Missing(said["missing"].as_array()?.iter().filter_map(|tool| tool.as_str().map(str::to_owned)).collect())),
        _ => None,
    }
}
