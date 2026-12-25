//! The program, `atrium-server`: the server, and the commands beside it.

use std::process::ExitCode;

use atrium_server::{app, browser, cli};
use tokio::task::LocalSet;

/// Windows gives a main thread 1 MB, too little for the server: it runs on a thread with what macOS and Linux give.
const STACK: usize = 8 * 1024 * 1024;

fn main() -> ExitCode {
    let server = match std::thread::Builder::new().name("main".to_owned()).stack_size(STACK).spawn(run) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("atrium-server cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    // a panic was told as it happened, and ends the program as it does on a main thread
    server.join().unwrap_or_else(|_| ExitCode::from(101))
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("{}", atrium_server::version());
        return ExitCode::SUCCESS;
    }
    // one thread: the server's state is shared without locks
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("atrium-server cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let ended = LocalSet::new().block_on(&runtime, async move {
        match args.first().map(String::as_str) {
            Some("playwright-filter") => ExitCode::from(u8::try_from(browser::shared::playwright_filter(&args[1..]).await).unwrap_or(1)),
            Some("machine") => cli::machine(&args[1..]).await,
            _ => app::boot::serve(args).await,
        }
    });
    // what still runs on another thread (a read of the app's channel) does not hold the stop
    runtime.shutdown_background();
    ended
}
