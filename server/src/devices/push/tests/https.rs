use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;

use crate::base::environment::Environment;
use crate::devices::push::{
    https::Https,
    web::{PushWire, WebRequest},
};

fn environment(pairs: &[(&str, &str)]) -> Environment {
    pairs.iter().map(|&(name, value)| (name.to_owned(), value.to_owned())).collect()
}

fn message(url: &str) -> WebRequest {
    WebRequest { url: Url::parse(url).unwrap(), headers: vec![("ttl", "86400".to_owned()), ("authorization", "vapid t=made-up".to_owned())], body: b"sealed".to_vec() }
}

const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/the-phones-own-address?x=1";

/// Reads up to the end of a request's head, and its body when it says how long it is.
async fn read_request(stream: &mut (impl tokio::io::AsyncRead + Unpin)) -> String {
    let mut read = Vec::new();
    let mut byte = [0];
    while !read.ends_with(b"\r\n\r\n") {
        assert_eq!(stream.read(&mut byte).await.unwrap(), 1, "closed before the end of the head");
        read.push(byte[0]);
    }
    let head = String::from_utf8(read).unwrap();
    let length = head.lines().find_map(|line| line.strip_prefix("content-length: ")).map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.unwrap();
    head + &String::from_utf8(body).unwrap()
}

async fn proxy() -> (TcpListener, Environment) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    (listener, environment(&[("NODE_USE_ENV_PROXY", "1"), ("HTTPS_PROXY", &address)]))
}

#[tokio::test]
async fn asks_the_proxy_for_the_push_service_and_never_says_the_phones_address() {
    let (listener, environment) = proxy().await;
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let asked = read_request(&mut stream).await;
        stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        asked
    });
    let why = Https::new(&environment).post(message(ENDPOINT)).await.err().unwrap();
    assert!(why.contains("403") && !why.contains("the-phones-own-address") && !why.contains("made-up"), "{why}");
    assert_eq!(server.await.unwrap(), "CONNECT fcm.googleapis.com:443 HTTP/1.1\r\nHost: fcm.googleapis.com:443\r\n\r\n");
}

#[tokio::test]
async fn says_so_when_the_proxy_is_not_an_address_rather_than_go_around_it() {
    let wire = Https::new(&environment(&[("NODE_USE_ENV_PROXY", "1"), ("HTTPS_PROXY", "proxy:8080")]));
    assert!(wire.post(message(ENDPOINT)).await.err().unwrap().contains("proxy"));
}

#[tokio::test]
async fn calls_nothing_outside_the_allowlist() {
    let (listener, environment) = proxy().await;
    for outside in ["https://attacker.example/x", "http://fcm.googleapis.com/x"] {
        assert_eq!(Https::new(&environment).post(message(outside)).await.err().unwrap(), "not a push service");
    }
    assert!(tokio::time::timeout(std::time::Duration::from_millis(100), listener.accept()).await.is_err(), "nothing was opened");
}

#[test]
fn goes_through_the_proxy_node_would_take_for_each_host() {
    use crate::devices::push::https::proxy_of;
    let with = |pairs: &[(&str, &str)], host| {
        let mut all = vec![("NODE_USE_ENV_PROXY", "1"), ("HTTPS_PROXY", "http://upper:1")];
        all.extend_from_slice(pairs);
        proxy_of(&environment(&all), host)
    };
    let upper = Some("http://upper:1".to_owned());
    // alone, HTTP_PROXY is the proxy of https too, as Node takes it
    let alone = [("NODE_USE_ENV_PROXY", "1"), ("HTTP_PROXY", "http://plain:1")];
    assert_eq!(proxy_of(&environment(&alone), "web.push.apple.com"), Some("http://plain:1".to_owned()));
    assert_eq!(with(&[("HTTP_PROXY", "http://plain:1")], "web.push.apple.com"), upper, "the https one wins");
    assert_eq!(with(&[], "web.push.apple.com"), upper);
    assert_eq!(with(&[("https_proxy", "http://lower:1")], "web.push.apple.com"), Some("http://lower:1".to_owned()));
    assert_eq!(proxy_of(&environment(&[("HTTPS_PROXY", "http://upper:1")]), "web.push.apple.com"), None, "not asked for");
    for around in ["*", "web.push.apple.com", "apple.com", ".push.apple.com", "*.apple.com", "x.io, web.push.apple.com:443", "WEB.Push.Apple.COM"] {
        assert_eq!(with(&[("NO_PROXY", around)], "web.push.apple.com"), None, "{around}");
    }
    for through in ["", "ple.com", "web.push.apple.com:80", "fcm.googleapis.com"] {
        assert_eq!(with(&[("no_proxy", through)], "web.push.apple.com"), upper, "{through}");
    }
}

#[cfg(unix)]
mod through_tls {
    use std::{path::Path, sync::Arc};

    use tokio_rustls::{
        TlsAcceptor, rustls,
        rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    };

    use super::*;

    /// An authority of the test, and the push service's certificate under it.
    fn certificates(folder: &Path) -> TlsAcceptor {
        std::fs::write(folder.join("san"), "subjectAltName=DNS:fcm.googleapis.com\n").unwrap();
        let openssl = |args: &str| {
            let done = std::process::Command::new("openssl").args(args.split(' ')).current_dir(folder).output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        };
        openssl("req -newkey rsa:2048 -nodes -x509 -days 2 -subj /CN=test -keyout ca.key -out ca.pem");
        openssl("req -newkey rsa:2048 -nodes -subj /CN=fcm.googleapis.com -keyout service.key -out service.csr");
        openssl("x509 -req -days 2 -in service.csr -CA ca.pem -CAkey ca.key -set_serial 1 -extfile san -out service.pem");
        let chain = vec![CertificateDer::from_pem_file(folder.join("service.pem")).unwrap()];
        let key = PrivateKeyDer::from_pem_file(folder.join("service.key")).unwrap();
        #[allow(deprecated)]
        let config = rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(chain, key).unwrap();
        TlsAcceptor::from(Arc::new(config))
    }

    /// The push service behind a proxy, once: what was asked of it; it answers `answer`.
    async fn service(listener: TcpListener, tls: TlsAcceptor, answer: &'static [u8]) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        read_request(&mut stream).await;
        stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.unwrap();
        let mut stream = tls.accept(stream).await.unwrap();
        let asked = read_request(&mut stream).await;
        stream.write_all(answer).await.unwrap();
        stream.shutdown().await.unwrap();
        asked
    }

    async fn exchange(answer: &'static [u8]) -> (String, u16, String) {
        let folder = tempfile::tempdir().unwrap();
        let tls = certificates(folder.path());
        let (listener, mut environment) = proxy().await;
        environment.insert("NODE_EXTRA_CA_CERTS".to_owned(), folder.path().join("ca.pem").to_str().unwrap().to_owned());
        let server = tokio::spawn(service(listener, tls, answer));
        let answered = Https::new(&environment).post(message(ENDPOINT)).await.unwrap();
        (server.await.unwrap(), answered.status, answered.body)
    }

    #[tokio::test]
    async fn posts_over_tls_and_follows_no_redirect() {
        let (asked, status, body) = exchange(b"HTTP/1.1 302 Found\r\nLocation: https://attacker.example/\r\nContent-Length: 0\r\n\r\n").await;
        assert_eq!((status, body.as_str()), (302, ""));
        assert!(asked.starts_with("POST /fcm/send/the-phones-own-address?x=1 HTTP/1.1\r\n"), "{asked}");
        for head in ["host: fcm.googleapis.com\r\n", "ttl: 86400\r\n", "authorization: vapid t=made-up\r\n", "content-length: 6\r\n"] {
            assert!(asked.contains(head), "{asked}");
        }
        assert!(asked.ends_with("\r\n\r\nsealed"), "{asked}");
    }

    #[tokio::test]
    async fn reads_why_the_push_service_refuses() {
        let (_, status, body) = exchange(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 32\r\n\r\n{\"reason\":\"VapidPkHashMismatch\"}").await;
        assert_eq!((status, body.as_str()), (403, "{\"reason\":\"VapidPkHashMismatch\"}"));
    }
}
