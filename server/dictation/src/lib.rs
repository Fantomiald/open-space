//! The HTTP side of snowkite-dictation, given what hears. It listens on 127.0.0.1 behind an address nobody else knows,
//! only takes raw speech (audio/l16) posted there, and says where it is in one line of JSON on stdout. The server
//! holds its stdin open for as long as it wants to be heard, and the end of it is the end of the program.

use std::io;
use std::sync::Arc;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode, header};
use hyper_util::rt::TokioIo;
use ring::rand::{SecureRandom, SystemRandom};
use tokio::net::TcpListener;

/// Ends the process when stdin does: from a thread of its own, so that it works while the engine loads or hears.
pub fn end_with_stdin() {
    std::thread::spawn(|| {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        leave();
    });
}

/// Ends the process where it stands. The usual way out runs the C++ clean up of the engine, which crashes under a
/// thread that loads or hears.
fn leave() -> ! {
    #[cfg(unix)]
    // SAFETY: nothing is left to write, the one line of stdout went at its end
    unsafe {
        libc::_exit(0)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        // SAFETY: this process, which is there
        unsafe { TerminateProcess(GetCurrentProcess(), 0) };
        std::process::abort()
    }
}

/// Serves until the process ends. `hear` is given a rate and samples, one recording at a time; none: it could not.
pub fn run(hear: impl Fn(i32, &[f32]) -> Option<String> + Send + Sync + 'static) -> io::Result<()> {
    let mut secret = [0; 24];
    SystemRandom::new().fill(&mut secret).map_err(|_| io::Error::other("the system gave no random bytes"))?;
    let path: String = std::iter::once("/".to_owned()).chain(secret.iter().map(|byte| format!("{byte:02x}"))).collect();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().build()?;
    runtime.block_on(serve(Arc::new(path), Arc::new(hear)))
}

async fn serve<Hear>(path: Arc<String>, hear: Arc<Hear>) -> io::Result<()>
where
    Hear: Fn(i32, &[f32]) -> Option<String> + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    println!("{}", serde_json::json!({ "address": format!("http://{}{path}", listener.local_addr()?) }));
    loop {
        let (stream, _) = listener.accept().await?;
        let (path, hear) = (path.clone(), hear.clone());
        tokio::spawn(async move {
            let service = service_fn(move |request| answer(request, path.clone(), hear.clone()));
            if let Err(error) = http1::Builder::new().serve_connection(TokioIo::new(stream), service).await {
                eprintln!("snowkite-dictation: {error}");
            }
        });
    }
}

/// The rate of `audio/l16;rate=16000`, which the server checked.
fn rate_of(kind: &str) -> Option<i32> {
    let rate = kind.strip_prefix("audio/l16;rate=")?;
    if !(4..=6).contains(&rate.len()) || !rate.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    rate.parse().ok().filter(|&rate| rate > 0)
}

fn reply(status: StatusCode, body: String) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body)));
    *response.status_mut() = status;
    response
}

async fn answer(request: Request<Incoming>, path: Arc<String>, hear: Arc<impl Fn(i32, &[f32]) -> Option<String>>) -> Result<Response<Full<Bytes>>, hyper::Error> {
    let kind = request.headers().get(header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok());
    let rate = kind.and_then(rate_of).filter(|_| request.method() == Method::POST && request.uri() == path.as_str());
    let Some(rate) = rate else {
        // read and dropped: closed with a body unread, the connection is reset before the answer is read
        let mut body = request.into_body();
        while body.frame().await.is_some() {}
        return Ok(reply(StatusCode::NOT_FOUND, String::new()));
    };
    let bytes = request.into_body().collect().await?.to_bytes();
    let samples: Vec<f32> = bytes.as_chunks::<2>().0.iter().map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32_768.0).collect();
    // under 10 ms there is no word, and the engine dies of a few samples
    let short = samples.len() < rate as usize / 100;
    // on the only thread of the runtime: the next recording waits
    let Some(text) = (if short { Some(String::new()) } else { hear(rate, &samples) }) else { return Ok(reply(StatusCode::INTERNAL_SERVER_ERROR, String::new())) };
    let mut response = reply(StatusCode::OK, serde_json::json!({ "text": text }).to_string());
    response.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static("application/json"));
    Ok(response)
}
