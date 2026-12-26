//! What carries a call to Telegram: api.telegram.org and nothing else, behind a trait so that a test sends nothing out.

use std::{io, pin::pin, sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Method, client::conn::http1, header};
use hyper_util::rt::TokioIo;
use shared::types::Secret;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        ClientConfig, RootCertStore,
        pki_types::{CertificateDer, ServerName, pem::PemObject},
    },
};
use url::{Position, Url};

use super::MAX_SEND;
use crate::base::{environment::Environment, net};

/// One request to api.telegram.org. The path holds the bot's token, so it is a secret.
#[derive(Debug, Clone)]
pub struct Request {
    /// else a GET
    pub post: bool,
    pub path: Secret,
    pub content_type: Option<String>,
    pub body: Bytes,
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

pub trait Wire {
    /// The answer, or why there is none: a text that holds nothing of the request.
    fn fetch(&self, request: Request) -> LocalBoxFuture<'_, Result<Response, String>>;
}

const HOST: &str = "api.telegram.org";
const PORT: u16 = 443;
/// To reach Telegram, the proxy and the handshakes included.
const CONNECT: Duration = Duration::from_secs(10);
/// For an answer, as Node's fetch gives it, and longer when there is much to send: 16 KB a second at the least.
const ANSWER: Duration = Duration::from_secs(300);
const SLOWEST: u64 = 16 * 1024;

/// The proxy to go through, as Node's `NODE_USE_ENV_PROXY` picks it; None to go straight there.
fn proxy_of(environment: &Environment) -> Option<String> {
    let value = |name: &str| environment.get(&name.to_lowercase()).or_else(|| environment.get(name)).filter(|value| !value.is_empty());
    if environment.get("NODE_USE_ENV_PROXY").map(String::as_str) != Some("1") {
        return None;
    }
    let around = value("NO_PROXY").is_some_and(|list| list.split([',', ' ']).any(goes_around));
    // as `fetch` of Node: without one for https, the one of http
    (!around).then(|| value("HTTPS_PROXY").or_else(|| value("HTTP_PROXY")).cloned()).flatten()
}

/// Whether an entry of NO_PROXY covers Telegram: `*`, its name or a domain above it, on its port when one is given.
fn goes_around(entry: &str) -> bool {
    if entry == "*" {
        return true;
    }
    let (name, port) = entry.rsplit_once(':').and_then(|(name, port)| Some((name, Some(port.parse::<u16>().ok()?)))).unwrap_or((entry, None));
    let name = name.trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase();
    port.is_none_or(|port| port == PORT) && (HOST == name || HOST.ends_with(&format!(".{name}")))
}

trait Stream: AsyncRead + AsyncWrite + Unpin {}
impl<T: AsyncRead + AsyncWrite + Unpin> Stream for T {}
type Pipe = Box<dyn Stream>;

/// A user name or a password of the proxy's address, its `%xx` read.
fn decoded(part: &str) -> String {
    let form = format!("k={}", part.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(form.as_bytes()).next().map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// Telegram over the network.
pub struct Https {
    tls: TlsConnector,
    proxy: Option<String>,
}

impl Https {
    /// `environment`: the server's, for the proxy and the extra authorities it names to Node.
    pub fn new(environment: &Environment) -> Self {
        let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        if let Some(file) = environment.get("NODE_EXTRA_CA_CERTS").filter(|file| !file.is_empty()) {
            // as Node does: a file that cannot be read is said and left aside
            match CertificateDer::pem_file_iter(file) {
                Ok(certificates) => {
                    roots.add_parsable_certificates(certificates.flatten());
                }
                Err(error) => eprintln!("Ignoring the extra certificates of {file}: {error}"),
            }
        }
        // ring, the one provider rustls is built with here, which it calls deprecated for having no post-quantum exchange
        #[allow(deprecated)]
        let config = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
        Self { tls: TlsConnector::from(Arc::new(config)), proxy: proxy_of(environment) }
    }

    async fn secure(&self, host: &str, pipe: Pipe) -> io::Result<Pipe> {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| io::Error::other("not a host name"))?;
        Ok(Box::new(self.tls.connect(name, pipe).await?))
    }

    /// A stream to Telegram, TLS not begun: straight, or a tunnel the proxy opens.
    async fn reach(&self) -> io::Result<Pipe> {
        let Some(proxy) = &self.proxy else {
            return Ok(Box::new(net::connect(HOST, PORT).await?));
        };
        // never around a proxy that was asked for, even one that cannot be read
        let unreadable = || io::Error::other("the address of the proxy (HTTPS_PROXY or HTTP_PROXY) is not an http or https one");
        let url = Url::parse(proxy).ok().filter(|url| matches!(url.scheme(), "http" | "https")).ok_or_else(unreadable)?;
        let host = url.host_str().ok_or_else(unreadable)?.trim_matches(['[', ']']);
        let port = url.port_or_known_default().ok_or_else(unreadable)?;
        let mut pipe: Pipe = Box::new(net::connect(host, port).await?);
        if url.scheme() == "https" {
            pipe = self.secure(host, pipe).await?;
        }
        let mut ask = format!("CONNECT {HOST}:{PORT} HTTP/1.1\r\nHost: {HOST}:{PORT}\r\n");
        if !url.username().is_empty() || url.password().is_some() {
            let credentials = format!("{}:{}", decoded(url.username()), decoded(url.password().unwrap_or_default()));
            ask += &format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode(credentials));
        }
        ask += "\r\n";
        pipe.write_all(ask.as_bytes()).await?;
        pipe.flush().await?;
        // byte by byte: what follows the head belongs to TLS
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 8192 {
                return Err(io::Error::other("the proxy answered too long a head"));
            }
            head.push(pipe.read_u8().await?);
        }
        let status = String::from_utf8_lossy(&head);
        let status = status.lines().next().unwrap_or_default();
        if status.split(' ').nth(1) != Some("200") {
            return Err(io::Error::other(format!("the proxy refused: {status}")));
        }
        Ok(pipe)
    }

    /// One request on a connection of its own, closed with it: a call given up leaves nothing behind.
    // ponytail: a handshake for each call, a few tens of ms where messages are a second apart; keep connections when it is felt
    async fn exchange(&self, request: Request) -> Result<Response, String> {
        let url = Url::parse(&format!("https://{HOST}{}", request.path.expose())).map_err(|error| error.to_string())?;
        let method = if request.post { Method::POST } else { Method::GET };
        let limit = ANSWER + Duration::from_secs(request.body.len() as u64 / SLOWEST);
        let mut builder = hyper::Request::builder().method(method).uri(&url[Position::BeforePath..Position::AfterQuery]).header(header::HOST, HOST);
        if let Some(content_type) = &request.content_type {
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        // what hyper says of a request it refuses does not quote it, so never the token
        let request = builder.body(Full::new(request.body)).map_err(|error| error.to_string())?;
        let connected = async {
            let pipe = self.reach().await?;
            let pipe = self.secure(HOST, pipe).await?;
            http1::handshake(TokioIo::new(pipe)).await.map_err(io::Error::other)
        };
        let (mut sender, connection) =
            tokio::time::timeout(CONNECT, connected).await.map_err(|_| format!("cannot reach {HOST} in time"))?.map_err(|error| format!("cannot reach {HOST}: {error}"))?;
        let answered = async {
            let response = sender.send_request(request).await.map_err(|error| error.to_string())?;
            let status = response.status().as_u16();
            let body = Limited::new(response.into_body(), MAX_SEND as usize).collect().await.map_err(|error| error.to_string())?;
            Ok::<_, String>(Response { status, body: body.to_bytes().to_vec() })
        };
        // the connection is driven here, not on a task of its own, so that it ends with this call
        let driven = async {
            let mut answered = pin!(answered);
            let mut connection = pin!(connection);
            let mut closed = false;
            loop {
                tokio::select! {
                    biased;
                    answer = &mut answered => return answer,
                    _ = &mut connection, if !closed => closed = true,
                }
            }
        };
        tokio::time::timeout(limit, driven).await.map_err(|_| format!("no answer from {HOST} in time"))?
    }
}

impl Wire for Https {
    fn fetch(&self, request: Request) -> LocalBoxFuture<'_, Result<Response, String>> {
        Box::pin(self.exchange(request))
    }
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;

    const TOKEN: &str = "123456:made-up_token";

    fn environment(pairs: &[(&str, &str)]) -> Environment {
        pairs.iter().map(|&(name, value)| (name.to_owned(), value.to_owned())).collect()
    }

    fn get_me() -> Request {
        Request { post: true, path: Secret::from(format!("/bot{TOKEN}/getMe")), content_type: Some("application/json".to_owned()), body: Bytes::from_static(b"{}") }
    }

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

    async fn proxy() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        (listener, address)
    }

    #[test]
    fn takes_the_proxy_node_would_take() {
        let with = |pairs: &[(&str, &str)]| {
            let mut all = vec![("NODE_USE_ENV_PROXY", "1"), ("HTTPS_PROXY", "http://upper:1")];
            all.extend_from_slice(pairs);
            proxy_of(&environment(&all))
        };
        let upper = Some("http://upper:1".to_owned());
        assert_eq!(with(&[]), upper);
        assert_eq!(with(&[("https_proxy", "http://lower:1")]), Some("http://lower:1".to_owned()));
        assert_eq!(proxy_of(&environment(&[("HTTPS_PROXY", "http://upper:1")])), None, "not asked for");
        assert_eq!(with(&[("NODE_USE_ENV_PROXY", "0")]), None);
        assert_eq!(with(&[("HTTPS_PROXY", "")]), None);
        // alone, it is the proxy of https too, as Node takes it
        assert_eq!(proxy_of(&environment(&[("NODE_USE_ENV_PROXY", "1"), ("HTTP_PROXY", "http://plain:1")])), Some("http://plain:1".to_owned()));
        assert_eq!(with(&[("HTTP_PROXY", "http://plain:1")]), upper, "the https one wins");
        for around in ["*", "api.telegram.org", "telegram.org", ".telegram.org", "*.telegram.org", "x.io, api.telegram.org:443", "x.io api.telegram.org", "API.Telegram.ORG"] {
            assert_eq!(with(&[("NO_PROXY", around)]), None, "{around}");
            assert_eq!(with(&[("no_proxy", around)]), None, "{around}");
        }
        for through in ["", "gram.org", "api.telegram.org:80", "127.0.0.1,localhost", "org.telegram"] {
            assert_eq!(with(&[("NO_PROXY", through)]), upper, "{through}");
        }
    }

    #[tokio::test]
    async fn asks_the_proxy_for_telegram_and_nothing_else_and_never_says_the_token() {
        let (listener, address) = proxy().await;
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let asked = read_request(&mut stream).await;
            stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await.unwrap();
            asked
        });
        let wire = Https::new(&environment(&[("NODE_USE_ENV_PROXY", "1"), ("HTTPS_PROXY", &format!("http://us%40er:p%26ss+@{address}"))]));
        let why = wire.fetch(get_me()).await.unwrap_err();
        assert!(why.contains("403") && !why.contains(TOKEN) && !why.contains("p%26ss"), "{why}");
        let asked = server.await.unwrap();
        // base64 of us@er:p&ss+
        assert_eq!(asked, "CONNECT api.telegram.org:443 HTTP/1.1\r\nHost: api.telegram.org:443\r\nProxy-Authorization: Basic dXNAZXI6cCZzcys=\r\n\r\n");
    }

    #[tokio::test]
    async fn says_so_when_the_proxy_is_not_an_address_rather_than_go_around_it() {
        let wire = Https::new(&environment(&[("NODE_USE_ENV_PROXY", "1"), ("HTTP_PROXY", "proxy:8080")]));
        // the variable the user did set is among those named
        assert!(wire.fetch(get_me()).await.unwrap_err().contains("HTTPS_PROXY or HTTP_PROXY"));
    }

    #[cfg(unix)]
    mod through_tls {
        use std::{path::Path, sync::Arc};

        use tokio::net::TcpStream;
        use tokio_rustls::{TlsAcceptor, rustls, server::TlsStream};

        use super::*;

        /// An authority of the test, and api.telegram.org's certificate under it.
        fn certificates(folder: &Path) -> TlsAcceptor {
            std::fs::write(folder.join("san"), "subjectAltName=DNS:api.telegram.org\n").unwrap();
            let openssl = |args: &str| {
                let done = std::process::Command::new("openssl").args(args.split(' ')).current_dir(folder).output().unwrap();
                assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
            };
            openssl("req -newkey rsa:2048 -nodes -x509 -days 2 -subj /CN=test -keyout ca.key -out ca.pem");
            openssl("req -newkey rsa:2048 -nodes -subj /CN=api.telegram.org -keyout telegram.key -out telegram.csr");
            openssl("x509 -req -days 2 -in telegram.csr -CA ca.pem -CAkey ca.key -set_serial 1 -extfile san -out telegram.pem");
            let chain = vec![CertificateDer::from_pem_file(folder.join("telegram.pem")).unwrap()];
            let key = rustls::pki_types::PrivateKeyDer::from_pem_file(folder.join("telegram.key")).unwrap();
            #[allow(deprecated)]
            let config = rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(chain, key).unwrap();
            TlsAcceptor::from(Arc::new(config))
        }

        /// Telegram behind a proxy, once: what was asked of it, and the connection to answer on.
        async fn telegram(listener: TcpListener, tls: TlsAcceptor) -> (String, TlsStream<TcpStream>) {
            let (mut stream, _) = listener.accept().await.unwrap();
            read_request(&mut stream).await;
            stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.unwrap();
            let mut stream = tls.accept(stream).await.unwrap();
            (read_request(&mut stream).await, stream)
        }

        fn wire(address: &str, authority: Option<&Path>) -> Https {
            let proxy = format!("http://{address}");
            let mut pairs = vec![("NODE_USE_ENV_PROXY", "1"), ("HTTPS_PROXY", proxy.as_str())];
            if let Some(authority) = authority {
                pairs.push(("NODE_EXTRA_CA_CERTS", authority.to_str().unwrap()));
            }
            Https::new(&environment(&pairs))
        }

        #[tokio::test]
        async fn speaks_http_over_tls_and_trusts_the_authority_named_to_node() {
            let folder = tempfile::tempdir().unwrap();
            let tls = certificates(folder.path());
            let (listener, address) = proxy().await;
            let server = tokio::spawn(async move {
                let (asked, mut stream) = telegram(listener, tls).await;
                stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope").await.unwrap();
                stream.shutdown().await.unwrap();
                asked
            });
            let response = wire(&address, Some(&folder.path().join("ca.pem"))).fetch(get_me()).await.unwrap();
            assert_eq!((response.status, response.body.as_slice()), (401, b"nope".as_slice()));
            let asked = server.await.unwrap();
            assert!(asked.starts_with("POST /bot123456:made-up_token/getMe HTTP/1.1\r\n"), "{asked}");
            assert!(asked.contains("\r\nhost: api.telegram.org\r\n") && asked.contains("\r\ncontent-type: application/json\r\n") && asked.ends_with("\r\n\r\n{}"), "{asked}");
        }

        #[tokio::test]
        async fn refuses_a_certificate_nobody_vouches_for() {
            let folder = tempfile::tempdir().unwrap();
            let tls = certificates(folder.path());
            let (listener, address) = proxy().await;
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                read_request(&mut stream).await;
                stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.unwrap();
                tls.accept(stream).await.is_ok()
            });
            let why = wire(&address, None).fetch(get_me()).await.unwrap_err();
            assert!(why.contains("certificate"), "{why}");
            assert!(!server.await.unwrap(), "no request went out");
        }

        #[tokio::test]
        async fn gives_up_on_an_answer_that_never_comes_and_closes_when_given_up() {
            let folder = tempfile::tempdir().unwrap();
            let tls = certificates(folder.path());
            let authority = folder.path().join("ca.pem");
            // never answered: the wait ends by itself
            let (listener, address) = proxy().await;
            let (arrived, asked) = tokio::sync::oneshot::channel();
            let acceptor = tls.clone();
            let server = tokio::spawn(async move {
                let (_, stream) = telegram(listener, acceptor).await;
                arrived.send(()).unwrap();
                stream
            });
            let client = wire(&address, Some(&authority));
            let start = tokio::time::Instant::now();
            let (answer, ()) = tokio::join!(client.fetch(get_me()), async {
                asked.await.unwrap();
                tokio::time::pause();
            });
            assert!(answer.unwrap_err().contains("in time"));
            assert!(start.elapsed() >= Duration::from_secs(300));
            server.await.unwrap();
            tokio::time::resume();
            // given up by its caller: the connection is closed, nothing goes on by itself
            let (listener, address) = proxy().await;
            let (arrived, asked) = tokio::sync::oneshot::channel();
            let server = tokio::spawn(async move {
                let (_, mut stream) = telegram(listener, tls).await;
                arrived.send(()).unwrap();
                let mut rest = Vec::new();
                let _ = stream.read_to_end(&mut rest).await;
                rest
            });
            let client = wire(&address, Some(&authority));
            tokio::select! {
                answer = client.fetch(get_me()) => panic!("answered: {answer:?}"),
                _ = asked => {}
            }
            let closed = tokio::time::timeout(Duration::from_secs(10), server).await.expect("the connection is still open");
            assert!(closed.unwrap().is_empty());
        }
    }
}
