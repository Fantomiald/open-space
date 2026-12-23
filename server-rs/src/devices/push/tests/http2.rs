use std::{cell::Cell, rc::Rc, time::Duration};

use bytes::Bytes;
use tokio::{net::TcpListener, task::spawn_local};

use super::local;
use crate::devices::push::{
    apns::{APNS_PRODUCTION, APNS_SANDBOX, ApnsAnswer, ApnsRequest, ApnsWire},
    http2::Http2,
};

/// What the fake Apple does with a request.
#[derive(Clone, Copy)]
enum Does {
    Nothing,
    Answers(u16, &'static str),
    /// answers, then closes the connection
    AnswersAndLeaves,
}

struct Server {
    port: u16,
    connections: Rc<Cell<usize>>,
    /// method, path, the headers it was sent and the body
    seen: Rc<std::cell::RefCell<Vec<(String, String)>>>,
}

/// HTTP/2 without TLS on this computer, doing for each request the next of `does`, then the last one.
async fn server(does: &'static [Does]) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (connections, seen) = (Rc::new(Cell::new(0)), Rc::new(std::cell::RefCell::new(Vec::new())));
    let (count, kept, requests) = (connections.clone(), seen.clone(), Rc::new(Cell::new(0)));
    spawn_local(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            count.set(count.get() + 1);
            let (requests, kept) = (requests.clone(), kept.clone());
            spawn_local(async move {
                let mut connection = h2::server::handshake(stream).await.unwrap();
                let mut silent = Vec::new();
                while let Some(Ok((mut request, mut respond))) = connection.accept().await {
                    let at = requests.replace(requests.get() + 1);
                    let what = *does.get(at).unwrap_or_else(|| does.last().unwrap());
                    let kept = kept.clone();
                    let head = format!(
                        "{} {} {}",
                        request.method(),
                        request.uri().path(),
                        request.headers().iter().map(|(name, value)| format!("{name}: {}", value.to_str().unwrap())).collect::<Vec<_>>().join("; ")
                    );
                    // the body is read on a task of its own: the connection has to go on for it to arrive
                    let read = spawn_local(async move {
                        let mut body = Vec::new();
                        while let Some(chunk) = request.body_mut().data().await {
                            body.extend_from_slice(&chunk.unwrap());
                        }
                        kept.borrow_mut().push((head, String::from_utf8(body).unwrap()));
                    });
                    match what {
                        Does::Nothing => silent.push(respond),
                        Does::Answers(status, text) => {
                            let response = hyper::Response::builder().status(status).body(()).unwrap();
                            let mut stream = respond.send_response(response, text.is_empty()).unwrap();
                            if !text.is_empty() {
                                stream.send_data(Bytes::from_static(text.as_bytes()), true).unwrap();
                            }
                        }
                        Does::AnswersAndLeaves => {
                            respond.send_response(hyper::Response::new(()), true).unwrap();
                            connection.graceful_shutdown();
                        }
                    }
                    drop(read);
                }
            });
        }
    });
    Server { port, connections, seen }
}

fn transport(server: &Server, wait: Duration) -> Http2 {
    let port = server.port;
    Http2::opening(move |_| Box::pin(async move { Ok(Box::new(tokio::net::TcpStream::connect(("127.0.0.1", port)).await?) as _) }), wait)
}

fn request() -> ApnsRequest {
    ApnsRequest { path: "/3/device/abc".to_owned(), headers: vec![("apns-topic", "app.acme.mobile".to_owned())], body: "{}".to_owned() }
}

async fn sent(server: &Server, count: usize) {
    for _ in 0..200 {
        if server.seen.borrow().len() >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

const LONG: Duration = Duration::from_secs(5);

#[tokio::test]
async fn posts_over_one_connection_and_reads_apples_reason() {
    local(async {
        let server = server(&[Does::Answers(200, ""), Does::Answers(200, ""), Does::Answers(400, "{\"reason\":\"BadDeviceToken\"}")]).await;
        let apple = transport(&server, LONG);
        let (first, second) = tokio::join!(apple.send(APNS_PRODUCTION, request()), apple.send(APNS_PRODUCTION, request()));
        assert_eq!((first.unwrap(), second.unwrap()), (ApnsAnswer { status: 200, reason: None }, ApnsAnswer { status: 200, reason: None }));
        assert_eq!(apple.send(APNS_PRODUCTION, request()).await.unwrap(), ApnsAnswer { status: 400, reason: Some("BadDeviceToken".to_owned()) });
        assert_eq!(server.connections.get(), 1);
        sent(&server, 3).await;
        let (head, body) = server.seen.borrow()[0].clone();
        assert!(head.starts_with("POST /3/device/abc "), "{head}");
        assert!(head.contains("apns-topic: app.acme.mobile") && head.contains("content-type: application/json"), "{head}");
        assert_eq!(body, "{}");
        // one connection a host
        apple.send(APNS_SANDBOX, request()).await.unwrap();
        assert_eq!(server.connections.get(), 2);
    })
    .await;
}

/// opens a new connection after a request that got no answer
#[tokio::test]
async fn opens_a_new_connection_after_a_request_that_got_no_answer() {
    local(async {
        let server = server(&[Does::Nothing, Does::Answers(200, "")]).await;
        let apple = transport(&server, Duration::from_millis(500));
        assert_eq!(apple.send(APNS_PRODUCTION, request()).await.unwrap_err(), "timeout");
        assert_eq!(apple.send(APNS_PRODUCTION, request()).await.unwrap().status, 200);
        assert_eq!(server.connections.get(), 2);
    })
    .await;
}

#[tokio::test]
async fn opens_a_new_connection_once_apple_closed_the_one_kept() {
    local(async {
        let server = server(&[Does::AnswersAndLeaves, Does::Answers(200, "")]).await;
        let apple = transport(&server, LONG);
        assert_eq!(apple.send(APNS_PRODUCTION, request()).await.unwrap().status, 200);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(apple.send(APNS_PRODUCTION, request()).await.unwrap().status, 200);
        assert_eq!(server.connections.get(), 2);
    })
    .await;
}

#[tokio::test]
async fn calls_no_other_host_and_says_when_apple_cannot_be_reached() {
    local(async {
        let tried = Rc::new(Cell::new(0));
        let count = tried.clone();
        let apple = Http2::opening(
            move |_| {
                count.set(count.get() + 1);
                Box::pin(async { Err(std::io::Error::other("offline")) })
            },
            LONG,
        );
        assert_eq!(apple.send("api.push.apple.com.evil.example", request()).await.unwrap_err(), "not an APNs host");
        assert_eq!(tried.get(), 0);
        assert!(apple.send(APNS_PRODUCTION, request()).await.unwrap_err().contains("offline"));
        assert!(apple.send(APNS_PRODUCTION, request()).await.unwrap_err().contains("offline"));
        assert_eq!(tried.get(), 2, "a failed connection is not kept");
    })
    .await;
}
