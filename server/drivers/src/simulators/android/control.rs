//! The touches and keys sent to an Android emulator, by the gRPC service every emulator of the SDK holds
//! (emulator/lib/emulator_controller.proto): unlike `adb shell input`, a finger is followed as it moves, and two at once.
//! gRPC is HTTP/2 with small messages: the few used here are written by hand rather than by a library.

use std::cell::RefCell;
use std::time::Duration;

use bytes::Bytes;
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use h2::client::SendRequest;
use h2::{RecvStream, SendStream};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::spawn_local;
use tokio::time::timeout;

const SERVICE: &str = "/android.emulation.control.EmulatorController";
const ANSWER: Duration = Duration::from_secs(5);

/// A field of a protobuf message.
pub enum Value<'a> {
    Number(i64),
    Text(&'a str),
    Message(Vec<u8>),
    /// a list of numbers, packed
    Floats(&'a [f32]),
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let more = value > 127;
        out.push((value & 127) as u8 | if more { 128 } else { 0 });
        value >>= 7;
        if value == 0 {
            return;
        }
    }
}

/// A protobuf message: whole numbers as varints, texts and messages by their length, a list of numbers as packed floats.
pub fn message(fields: &[(u32, Value)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (number, value) in fields {
        let tag = u64::from(*number) << 3;
        let content: &[u8] = match value {
            Value::Number(value) => {
                varint(&mut out, tag);
                varint(&mut out, *value as u64);
                continue;
            }
            Value::Text(text) => text.as_bytes(),
            Value::Message(content) => content,
            Value::Floats(floats) => &floats.iter().flat_map(|float| float.to_le_bytes()).collect::<Vec<_>>(),
        };
        varint(&mut out, tag | 2);
        varint(&mut out, content.len() as u64);
        out.extend_from_slice(content);
    }
    out
}

/// A message as gRPC sends it: not compressed, its length first.
pub fn framed(content: &[u8]) -> Vec<u8> {
    let length = u32::try_from(content.len()).unwrap_or(u32::MAX);
    [&[0][..], &length.to_be_bytes(), content].concat()
}

/// A finger on the screen, in its pixels.
pub struct Finger {
    pub x: i64,
    pub y: i64,
    pub down: bool,
}

/// `streamInputEvent`'s messages: a touch of one finger or two, a key by its name (keydown then keyup), a text.
pub fn touch_event(fingers: &[Finger]) -> Vec<u8> {
    use Value::Number as N;
    let touches: Vec<(u32, Value)> = fingers
        .iter()
        .zip(0..)
        .map(|(finger, identifier)| (1, Value::Message(message(&[(1, N(finger.x)), (2, N(finger.y)), (3, N(identifier)), (4, N(if finger.down { 1024 } else { 0 })), (7, N(1))]))))
        .collect();
    message(&[(2, Value::Message(message(&touches)))])
}

pub fn key_event(key: &str) -> Vec<u8> {
    message(&[(1, Value::Message(message(&[(2, Value::Number(2)), (4, Value::Text(key))])))])
}

pub fn text_event(text: &str) -> Vec<u8> {
    message(&[(1, Value::Message(message(&[(5, Value::Text(text))])))])
}

/// How a device is held, in degrees about its screen's axis: turned a quarter, Android turns what it shows.
const ROTATION: i64 = 1;

/// What is asked of an emulator's service; a test gives its own.
pub trait Control {
    /// In the order given: all go by one stream.
    fn input(&self, event: Vec<u8>);
    fn turn(&self, degrees: f32) -> LocalBoxFuture<'static, Result<(), String>>;
    fn paste(&self, text: String) -> LocalBoxFuture<'static, Result<(), String>>;
    fn close(&self);
}

enum Command {
    Input(Vec<u8>),
    Ask(&'static str, Vec<u8>, oneshot::Sender<Result<(), String>>),
}

/// The connection to an emulator's service, with the token it writes for its user.
pub struct EmulatorControl {
    /// none once closed
    commands: RefCell<Option<mpsc::UnboundedSender<Command>>>,
}

impl EmulatorControl {
    pub fn new(port: u16, token: &str) -> Self {
        let (commands, asked) = mpsc::unbounded_channel();
        spawn_local(serve(port, format!("Bearer {token}"), asked));
        Self { commands: RefCell::new(Some(commands)) }
    }

    fn send(&self, command: Command) {
        if let Some(commands) = self.commands.borrow().as_ref() {
            let _ = commands.send(command);
        }
    }

    /// One question; an error unless it was done.
    fn ask(&self, method: &'static str, content: Vec<u8>) -> LocalBoxFuture<'static, Result<(), String>> {
        let (tell, told) = oneshot::channel();
        self.send(Command::Ask(method, content, tell));
        async move { told.await.unwrap_or_else(|_| Err(format!("the emulator refused {method}"))) }.boxed_local()
    }
}

impl Control for EmulatorControl {
    fn input(&self, event: Vec<u8>) {
        self.send(Command::Input(event));
    }

    fn turn(&self, degrees: f32) -> LocalBoxFuture<'static, Result<(), String>> {
        let model = Value::Message(message(&[(1, Value::Floats(&[0.0, 0.0, degrees]))]));
        self.ask("setPhysicalModel", message(&[(1, Value::Number(ROTATION)), (3, model)]))
    }

    fn paste(&self, text: String) -> LocalBoxFuture<'static, Result<(), String>> {
        self.ask("setClipboard", message(&[(1, Value::Text(&text))]))
    }

    fn close(&self) {
        self.commands.borrow_mut().take();
    }
}

fn request(port: u16, token: &str, method: &str) -> Result<hyper::Request<()>, String> {
    hyper::Request::post(format!("http://127.0.0.1:{port}{SERVICE}/{method}"))
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .header("authorization", token)
        .body(())
        .map_err(|error| error.to_string())
}

async fn connect(port: u16) -> Result<SendRequest<Bytes>, String> {
    let why = |error: &dyn std::fmt::Display| error.to_string();
    let stream = TcpStream::connect(("127.0.0.1", port)).await.map_err(|error| why(&error))?;
    let (sender, connection) = h2::client::handshake(stream).await.map_err(|error| why(&error))?;
    spawn_local(connection);
    Ok(sender)
}

/// The one task that speaks to the service, so that what is asked leaves in order. It ends, and the connection with it,
/// once the control is closed.
async fn serve(port: u16, token: String, mut commands: mpsc::UnboundedReceiver<Command>) {
    let mut connection: Option<SendRequest<Bytes>> = None;
    let mut inputs: Option<(SendStream<Bytes>, h2::client::ResponseFuture)> = None;
    while let Some(command) = commands.recv().await {
        let ready = match connection.take() {
            Some(sender) => sender.ready().await.map_err(|error| error.to_string()),
            None => Err(String::new()),
        };
        // a connection that broke is made again
        let ready = match ready {
            Ok(sender) => Ok(sender),
            Err(_) => match timeout(ANSWER, connect(port)).await {
                Ok(Ok(sender)) => sender.ready().await.map_err(|error| error.to_string()),
                Ok(Err(why)) => Err(why),
                Err(_) => Err("the emulator does not answer".to_owned()),
            },
        };
        let mut sender = match ready {
            Ok(sender) => sender,
            Err(why) => {
                if let Command::Ask(_, _, tell) = command {
                    let _ = tell.send(Err(why));
                }
                continue;
            }
        };
        match command {
            Command::Input(event) => {
                let data = Bytes::from(framed(&event));
                let sent = inputs.as_mut().is_some_and(|(stream, _)| stream.send_data(data.clone(), false).is_ok());
                if !sent {
                    inputs = request(port, &token, "streamInputEvent").ok().and_then(|request| {
                        let (answer, mut stream) = sender.send_request(request, false).ok()?;
                        stream.send_data(data, false).ok()?;
                        Some((stream, answer))
                    });
                }
            }
            Command::Ask(method, content, tell) => {
                let asked = request(port, &token, method).and_then(|request| {
                    let (answer, mut stream) = sender.send_request(request, false).map_err(|error| error.to_string())?;
                    stream.send_data(Bytes::from(framed(&content)), true).map_err(|error| error.to_string())?;
                    Ok((answer, stream))
                });
                match asked {
                    Ok((answer, mut stream)) => {
                        spawn_local(async move {
                            let refused = || Err(format!("the emulator refused {method}"));
                            let done = timeout(ANSWER, done(answer, method)).await.unwrap_or_else(|_| {
                                stream.send_reset(h2::Reason::CANCEL);
                                refused()
                            });
                            let _ = tell.send(done);
                        });
                    }
                    Err(why) => drop(tell.send(Err(why))),
                }
            }
        }
        connection = Some(sender);
    }
}

/// Reads an answer to its end: done when its status is 0.
async fn done(answer: h2::client::ResponseFuture, method: &str) -> Result<(), String> {
    let refused = || format!("the emulator refused {method}");
    let (head, mut body): (_, RecvStream) = answer.await.map_err(|error| error.to_string())?.into_parts();
    while let Some(piece) = body.data().await {
        let piece = piece.map_err(|error| error.to_string())?;
        let _ = body.flow_control().release_capacity(piece.len());
    }
    let trailers = body.trailers().await.map_err(|error| error.to_string())?;
    let said = |name: &str| trailers.as_ref().and_then(|trailers| trailers.get(name)).or_else(|| head.headers.get(name)).and_then(|value| value.to_str().ok());
    match said("grpc-status") {
        Some("0") => Ok(()),
        _ => Err(said("grpc-message").filter(|why| !why.is_empty()).map_or_else(refused, str::to_owned)),
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;

    use super::*;

    #[test]
    fn writes_the_messages_as_protobuf_has_them() {
        // TouchEvent { touches: [ { x: 300, y: 1, identifier: 0, pressure: 1024, expiration: 1 } ] } in InputEvent.touch_event
        assert_eq!(touch_event(&[Finger { x: 300, y: 1, down: true }]), [0x12, 14, 0x0a, 12, 0x08, 0xac, 0x02, 0x10, 1, 0x18, 0, 0x20, 0x80, 0x08, 0x38, 1]);
        assert_eq!(key_event("GoBack"), [0x0a, 10, 0x10, 2, 0x22, 6, b'G', b'o', b'B', b'a', b'c', b'k']);
        assert_eq!(text_event("a"), [0x0a, 3, 0x2a, 1, b'a']);
        assert_eq!(framed(&[7, 8]), [0, 0, 0, 0, 2, 7, 8]);
    }

    /// An emulator's service: tells what it is asked, and answers as said.
    async fn service(status: &'static str) -> (u16, mpsc::UnboundedReceiver<(String, String, Bytes)>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tell, asked) = mpsc::unbounded_channel();
        tokio::task::spawn_local(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut connection = h2::server::handshake(stream).await.unwrap();
            while let Some(Ok((request, mut respond))) = connection.accept().await {
                let tell = tell.clone();
                tokio::task::spawn_local(async move {
                    let path = request.uri().path().to_owned();
                    let token = request.headers()["authorization"].to_str().unwrap().to_owned();
                    let mut body = request.into_body();
                    let streamed = path.ends_with("streamInputEvent");
                    while let Some(Ok(piece)) = body.data().await {
                        let _ = body.flow_control().release_capacity(piece.len());
                        let _ = tell.send((path.clone(), token.clone(), piece));
                    }
                    if !streamed {
                        let mut answer = respond.send_response(hyper::Response::new(()), false).unwrap();
                        let mut trailers = hyper::HeaderMap::new();
                        trailers.insert("grpc-status", status.parse().unwrap());
                        answer.send_trailers(trailers).unwrap();
                    }
                });
            }
        });
        (port, asked)
    }

    async fn whole(asked: &mut mpsc::UnboundedReceiver<(String, String, Bytes)>, length: usize) -> (String, String, Vec<u8>) {
        let (path, token, piece) = asked.recv().await.unwrap();
        let mut body = piece.to_vec();
        while body.len() < length {
            body.extend_from_slice(&asked.recv().await.unwrap().2);
        }
        (path, token, body)
    }

    #[tokio::test]
    async fn asks_the_emulator_with_its_token_and_sends_the_touches_in_order_by_one_stream() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (port, mut asked) = service("0").await;
                let control = EmulatorControl::new(port, "t0ken");
                control.input(key_event("GoHome"));
                control.input(text_event("a"));
                let sent = [framed(&key_event("GoHome")), framed(&text_event("a"))].concat();
                let (path, token, body) = whole(&mut asked, sent.len()).await;
                assert_eq!((path.as_str(), token.as_str(), body), ("/android.emulation.control.EmulatorController/streamInputEvent", "Bearer t0ken", sent));
                control.paste("été".to_owned()).await.unwrap();
                let (path, _, body) = whole(&mut asked, 5).await;
                assert_eq!((path.rsplit('/').next(), body), (Some("setClipboard"), framed(&message(&[(1, Value::Text("été"))]))));
                control.turn(90.0).await.unwrap();
                assert_eq!(whole(&mut asked, 5).await.0.rsplit('/').next(), Some("setPhysicalModel"));
                control.close();
                assert!(control.turn(0.0).await.is_err(), "closed: nothing more is asked");
            })
            .await;
    }

    #[tokio::test]
    async fn says_when_the_emulator_refuses_or_is_not_there() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (port, _asked) = service("7").await;
                assert!(EmulatorControl::new(port, "t").turn(90.0).await.unwrap_err().contains("refused setPhysicalModel"));
                let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
                assert!(EmulatorControl::new(free, "t").turn(90.0).await.is_err());
            })
            .await;
    }
}
