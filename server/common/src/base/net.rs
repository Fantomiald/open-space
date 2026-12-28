//! Connecting out as Node did (`autoSelectFamily`): a network that drops IPv6 without a word must not cost the whole
//! time a call is given, with an IPv4 address waiting behind.

use std::future::{Future, pending};
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::FuturesUnordered;
use serde_json::Value;
use tokio::net::{TcpStream, lookup_host};
use tokio::time::sleep;

/// How long an address is given alone before the next one is tried beside it.
const NEXT_ADDRESS: Duration = Duration::from_millis(250);

/// `TcpStream::connect` that tries the addresses of `host` beside one another, the two families in turn.
pub async fn connect(host: &str, port: u16) -> io::Result<TcpStream> {
    first_to_answer(in_turns(lookup_host((host, port)).await?.collect()), TcpStream::connect).await
}

/// The family of the first address, then the other one, and so on: the order of each family is kept.
fn in_turns(addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let Some(first) = addresses.first().map(SocketAddr::is_ipv6) else { return addresses };
    let (ours, others): (Vec<_>, Vec<_>) = addresses.into_iter().partition(|address| address.is_ipv6() == first);
    let (mut ours, mut others) = (ours.into_iter(), others.into_iter());
    std::iter::from_fn(|| Some([ours.next(), others.next()]).filter(|pair| pair.iter().any(Option::is_some))).flatten().flatten().collect()
}

/// What the first address to answer gives. The next one is tried once the one before failed or stayed silent; those
/// still waiting are dropped with the call.
async fn first_to_answer<A, T, F: Future<Output = io::Result<T>>>(addresses: Vec<A>, attempt: impl Fn(A) -> F) -> io::Result<T> {
    let mut waiting = addresses.into_iter().peekable();
    let mut running = FuturesUnordered::new();
    let mut failed = io::Error::new(io::ErrorKind::NotFound, "the name has no address");
    loop {
        match waiting.next() {
            Some(address) => running.push(attempt(address)),
            None if running.is_empty() => return Err(failed),
            None => {}
        }
        let more = waiting.peek().is_some();
        tokio::select! {
            Some(answer) = running.next() => match answer {
                Ok(connected) => return Ok(connected),
                Err(error) => failed = error,
            },
            () = async { if more { sleep(NEXT_ADDRESS).await } else { pending().await } } => {}
        }
    }
}

/// `decodeURIComponent`: None where it would throw.
pub fn decode_uri_component(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let hex = part.get(..2).filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
        bytes.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(bytes).ok()
}

/// A JSON-RPC answer, and what the HTTP side does around it.
pub struct McpReply {
    pub status: u16,
    pub json: Option<Value>,
    /// sent first: the answer then goes as an event stream
    pub notification: Option<Value>,
    /// what the answer waits for, once the notification is sent
    pub ready: Option<LocalBoxFuture<'static, ()>>,
    /// called once the answer is sent
    pub sent: Option<Box<dyn FnOnce()>>,
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::*;

    /// 1 never answers, 2 refuses at once, 3 and up connect.
    async fn attempt(address: u8) -> io::Result<u8> {
        match address {
            1 => pending().await,
            2 => Err(io::Error::from(io::ErrorKind::ConnectionRefused)),
            other => Ok(other),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn goes_on_to_the_next_address_when_one_stays_silent_or_refuses() {
        let began = Instant::now();
        assert_eq!(first_to_answer(vec![1, 3], attempt).await.unwrap(), 3);
        assert_eq!(began.elapsed(), NEXT_ADDRESS);
        let began = Instant::now();
        assert_eq!(first_to_answer(vec![2, 3], attempt).await.unwrap(), 3);
        assert_eq!(began.elapsed(), Duration::ZERO, "a refusal is not waited on");
        assert_eq!(first_to_answer(vec![2, 2], attempt).await.unwrap_err().kind(), io::ErrorKind::ConnectionRefused);
        assert_eq!(first_to_answer(Vec::new(), attempt).await.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn takes_the_two_families_in_turn() {
        let addresses = |list: &[&str]| list.iter().map(|each| each.parse().unwrap()).collect::<Vec<SocketAddr>>();
        let found = addresses(&["[::1]:1", "[::2]:1", "[::3]:1", "10.0.0.1:1", "10.0.0.2:1"]);
        assert_eq!(in_turns(found), addresses(&["[::1]:1", "10.0.0.1:1", "[::2]:1", "10.0.0.2:1", "[::3]:1"]));
    }
}
