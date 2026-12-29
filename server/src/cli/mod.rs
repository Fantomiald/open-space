//! Commands of the program beside the server.

mod keys;
mod machine;
mod words;

#[cfg(test)]
mod tests;

use std::future::Future;
use std::io::{BufRead as _, IsTerminal as _, Write as _, stderr, stdin, stdout};
use std::process::ExitCode;

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use self::machine::{Keys, Terminal};
use crate::base::environment;

/// `snowkite-server machine …`, what Settings > Devices does for a computer with no screen.
pub async fn machine(args: &[String]) -> ExitCode {
    let home = std::env::home_dir().map(|home| home.to_string_lossy().into_owned()).unwrap_or_default();
    ExitCode::from(machine::run(args, &environment::current(), &home, &Console).await)
}

pub async fn os_secret(args: &[String]) -> ExitCode {
    let code = keys::run(args, &environment::current()).await;
    ExitCode::from(u8::try_from(code & 0xff).unwrap_or(1))
}

/// The terminal of this process. What cannot be written (a pipe closed) is dropped.
struct Console;

impl Terminal for Console {
    fn say(&self, text: &str) {
        let _ = writeln!(stdout(), "{text}");
    }

    fn complain(&self, text: &str) {
        let _ = writeln!(stderr(), "{text}");
    }

    fn prompt(&self, text: &str) {
        let _ = write!(stdout(), "{text}").and_then(|()| stdout().flush());
    }

    /// A keyboard keeps what is typed until it is read: it is flushed, then read. A pipe cannot be flushed: it is read
    /// from now on, and what comes before the question is dropped.
    fn keyboard(&self) -> Keys {
        let (send, typed) = unbounded_channel();
        if stdin().is_terminal() {
            Keys {
                typed,
                listen: Box::new(move || {
                    flush_typed();
                    read_lines(send);
                }),
            }
        } else {
            read_lines(send);
            Keys { typed, listen: Box::new(|| {}) }
        }
    }

    #[cfg(unix)]
    fn interrupt(&self) -> impl Future<Output = ()> + use<> {
        use tokio::signal::unix::{SignalKind, signal};
        let heard = signal(SignalKind::interrupt());
        async move {
            // not heard: Ctrl-C ends the program as it always does
            match heard {
                Ok(mut heard) => drop(heard.recv().await),
                Err(_) => std::future::pending().await,
            }
        }
    }

    #[cfg(windows)]
    fn interrupt(&self) -> impl Future<Output = ()> + use<> {
        let heard = tokio::signal::windows::ctrl_c();
        async move {
            match heard {
                Ok(mut heard) => drop(heard.recv().await),
                Err(_) => std::future::pending().await,
            }
        }
    }
}

/// On a thread of its own, which the end of the program does not wait for.
fn read_lines(send: UnboundedSender<String>) {
    std::thread::spawn(move || {
        for line in stdin().lock().lines() {
            let Ok(line) = line else { return };
            if send.send(line).is_err() {
                return;
            }
        }
    });
}

#[cfg(unix)]
fn flush_typed() {
    // SAFETY: a plain call on the standard input's descriptor; it touches no memory of ours
    unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };
}

#[cfg(windows)]
fn flush_typed() {
    use windows_sys::Win32::System::Console::{FlushConsoleInputBuffer, GetStdHandle, STD_INPUT_HANDLE};
    // SAFETY: the handle of the standard input, which is a console here
    unsafe { FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE)) };
}
