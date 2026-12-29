use std::io::{Read as _, stdin};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncWriteExt as _, stdout};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::tungstenite::Message;
use url::Url;

use crate::base::environment::Environment;
use crate::base::json;
use crate::browser::shared::asked_to_stop;
use crate::keys::secrets::command::{Handing, Order, Word};

const STOP_WAIT: Duration = Duration::from_secs(8);
const CLOSED_PIPE: i32 = 141;

fn order_of(args: &[String], env: &Environment) -> Option<Order> {
    let [handing, bash, asked @ ..] = args else { return None };
    let handing = match handing.as_str() {
        "run" => Handing::Variables,
        "file" => Handing::File,
        _ => return None,
    };
    let split = asked.iter().position(|arg| arg == "--")?;
    let names: Vec<String> = asked[..split].iter().flat_map(|names| names.split_whitespace()).map(str::to_owned).collect();
    let command = asked[split + 1..].to_vec();
    if names.is_empty() || command.is_empty() || (matches!(handing, Handing::File) && names.len() > 1) {
        return None;
    }
    let mut env = env.clone();
    env.remove("MSYS_NO_PATHCONV");
    let cwd = std::env::current_dir().ok()?.to_string_lossy().into_owned();
    Some(Order { handing, names, command, bash: bash.clone(), cwd, env, input: has_input() })
}

#[cfg(unix)]
fn has_input() -> bool {
    use std::os::fd::AsFd as _;
    use std::os::unix::fs::MetadataExt as _;
    let own = stdin().as_fd().try_clone_to_owned().and_then(|own| std::fs::File::from(own).metadata());
    let nothing = std::fs::metadata("/dev/null");
    match (own, nothing) {
        (Ok(own), Ok(nothing)) => own.rdev() != nothing.rdev() || own.rdev() == 0,
        (own, _) => own.is_ok(),
    }
}

#[cfg(windows)]
fn has_input() -> bool {
    true
}

fn read_input() -> (std::sync::mpsc::Sender<()>, mpsc::UnboundedReceiver<Vec<u8>>) {
    let (more, wanted) = std::sync::mpsc::channel();
    let (send, input) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut chunk = vec![0; 64 * 1024];
        while wanted.recv().is_ok() {
            let read = loop {
                match stdin().read(&mut chunk) {
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    read => break read.unwrap_or(0),
                }
            };
            if send.send(chunk[..read].to_vec()).is_err() || read == 0 {
                break;
            }
        }
    });
    (more, input)
}

pub(super) async fn run(args: &[String], env: &Environment) -> i32 {
    let Some(order) = order_of(args, env) else {
        eprintln!("os-secret run NAME... -- COMMAND...\nos-secret file NAME -- COMMAND...");
        return 2;
    };
    match hand_over(&order, env).await {
        Ok(code) => code,
        Err(why) => {
            eprintln!("{why}");
            1
        }
    }
}

async fn hand_over(order: &Order, env: &Environment) -> Result<i32, String> {
    let unreachable = |why: String| format!("os-secret cannot reach Snowkite: {why}");
    let address = env.get("OPEN_SPACE_SECRETS").ok_or("os-secret only works in a Snowkite session.")?;
    let url = Url::parse(address).map_err(|error| unreachable(error.to_string()))?;
    let host = format!("{}:{}", url.host_str().unwrap_or_default(), url.port_or_known_default().unwrap_or_default());
    let stream = TcpStream::connect(&host).await.map_err(|error| unreachable(error.to_string()))?;
    let (socket, _) = tokio_tungstenite::client_async(format!("ws://{host}{}/run", url.path()), stream).await.map_err(|error| unreachable(error.to_string()))?;
    let (mut sink, mut stream) = socket.split();
    sink.send(Message::text(json::stringify(order))).await.map_err(|error| unreachable(error.to_string()))?;
    let (more, mut input) = read_input();
    let mut signals = asked_to_stop();
    let mut stopped: Option<(i32, Instant)> = None;
    let mut out = stdout();
    loop {
        let message = tokio::select! {
            message = stream.next() => message,
            Some(bytes) = input.recv() => {
                let _ = sink.send(Message::binary(bytes)).await;
                continue;
            }
            Some(signal) = signals.recv() => {
                if stopped.is_some() {
                    return Ok(128 + signal);
                }
                stopped = Some((128 + signal, Instant::now() + STOP_WAIT));
                let _ = sink.send(Message::text("stop")).await;
                continue;
            }
            () = sleep_until(stopped.map_or_else(Instant::now, |(_, until)| until)), if stopped.is_some() => return Ok(stopped.map_or(1, |(code, _)| code)),
        };
        match message {
            Some(Ok(Message::Binary(bytes))) => {
                tokio::select! {
                    written = async { out.write_all(&bytes).await?; out.flush().await } => if written.is_err() {
                        return Ok(CLOSED_PIPE);
                    },
                    Some(signal) = signals.recv() => return Ok(128 + signal),
                }
            }
            Some(Ok(Message::Text(word))) => match serde_json::from_str(&word) {
                Ok(Word::More) => drop(more.send(())),
                Ok(Word::Refused(why)) => return Err(why),
                Ok(Word::Ended(code)) => return Ok(stopped.map_or(code, |(code, _)| code)),
                Err(_) => {}
            },
            Some(Ok(_)) => {}
            Some(Err(_)) | None => return Err("Snowkite closed before the command ended.".to_owned()),
        }
    }
}
