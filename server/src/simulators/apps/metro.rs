//! The server of a React Native app's code (Metro, started by Expo or React Native): found when the user already runs one,
//! started otherwise, asked to reload the app. One of the user's is used as it is and never stopped.

use std::collections::BTreeSet;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::Bytes;
use futures_util::SinkExt;
use futures_util::future::join_all;
use http_body_util::{BodyExt, Empty, Limited};
use hyper_util::rt::TokioIo;
use shared::types::AppKind;
use tokio::net::TcpStream;
use tokio::task::spawn_local;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

use super::node::upwards;
use crate::web::http::decode_uri_component;

pub const FIRST_PORT: u16 = 8081;
/// the ports looked at: Expo and React Native take the next one when theirs is used
const PORTS: u16 = 10;
const ANSWER: Duration = Duration::from_millis(1500);

pub fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_owned())
}

/// Whose code a port serves: a folder, "" for a Metro that does not say, None for anything else. Asked on a connection of
/// its own: one kept from a Metro since closed would hide the next one on its port.
pub async fn metro_at(port: u16) -> Option<String> {
    let asked = async {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.ok()?;
        let connection = spawn_local(connection);
        let request = hyper::Request::get("/status").header("host", format!("127.0.0.1:{port}")).body(Empty::<Bytes>::new()).ok()?;
        let answer = async {
            let answer = sender.send_request(request).await.ok()?;
            let root = answer.headers().get("x-react-native-project-root").and_then(|root| root.to_str().ok()).unwrap_or_default().to_owned();
            let body = Limited::new(answer.into_body(), 1000).collect().await.ok()?.to_bytes();
            let serves = String::from_utf8_lossy(&body).contains("packager-status:running");
            serves.then(|| decode_uri_component(&root).unwrap_or(root))
        }
        .await;
        connection.abort();
        answer
    };
    timeout(ANSWER, asked).await.ok().flatten()
}

/// The port that already serves this app's code, None when none does.
pub async fn running_metro(root: &Path, first: u16) -> Option<u16> {
    let wanted = real(root);
    let asked = (first..first.saturating_add(PORTS)).map(|port| {
        let wanted = &wanted;
        async move { metro_at(port).await.filter(|served| !served.is_empty() && real(Path::new(served)) == *wanted).map(|_| port) }
    });
    join_all(asked).await.into_iter().flatten().next()
}

/// Both are asked: macOS lets one program listen everywhere on a port another holds for this computer only.
fn is_free(port: u16) -> bool {
    let everywhere = TcpListener::bind(("::", port)).map_or_else(|error| error.kind() != std::io::ErrorKind::AddrInUse, |_| true);
    TcpListener::bind(("127.0.0.1", port)).is_ok() && everywhere
}

/// A port nobody listens on, nor is about to (`taken`).
pub async fn free_port(taken: &BTreeSet<u16>, first: u16) -> Option<u16> {
    (first..first.saturating_add(100)).find(|port| !taken.contains(port) && is_free(*port))
}

/// A program of the app's own packages, looked for up to the top of its repository (a monorepo keeps them there).
pub fn package_bin(root: &Path, name: &str) -> Option<PathBuf> {
    let name = if cfg!(windows) { format!("{name}.cmd") } else { name.to_owned() };
    upwards(root).into_iter().map(|folder| folder.join("node_modules/.bin").join(&name)).find(|file| file.exists())
}

/// The tool that runs an app's code.
pub fn tool_of(kind: &AppKind) -> &'static str {
    if *kind == AppKind::Expo { "expo" } else { "react-native" }
}

/// How to run such a program: Windows runs a .cmd by its shell only, given its path from the app's folder, which holds no
/// space.
pub fn bin_command(root: &Path, bin: &Path, args: &[&str]) -> (String, Vec<String>) {
    let args = args.iter().map(|arg| (*arg).to_owned());
    if cfg!(windows) {
        let below = bin.strip_prefix(root).unwrap_or(bin).to_string_lossy().into_owned();
        return ("cmd.exe".to_owned(), ["/d".to_owned(), "/c".to_owned(), below].into_iter().chain(args).collect());
    }
    (bin.to_string_lossy().into_owned(), args.collect())
}

/// The command that serves an app's code on a port, to this computer only (both listen to the whole network otherwise),
/// None when its packages are not installed.
pub fn metro_command(kind: &AppKind, root: &Path, port: u16) -> Option<(String, Vec<String>)> {
    let bin = package_bin(root, tool_of(kind))?;
    let host = if *kind == AppKind::Expo { "localhost" } else { "127.0.0.1" };
    Some(bin_command(root, &bin, &["start", "--port", &port.to_string(), "--host", host]))
}

/// Asks every app a Metro serves to read its code again.
pub async fn reload_apps(port: u16) -> bool {
    let asked = async {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        let (mut socket, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}/message"), stream).await.ok()?;
        socket.send(Message::text(r#"{"version":2,"method":"reload"}"#)).await.ok()?;
        // told already: how the socket ends changes nothing
        let _ = socket.close(None).await;
        Some(())
    };
    timeout(ANSWER, asked).await.ok().flatten().is_some()
}
