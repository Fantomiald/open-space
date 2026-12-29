//! The program, `snowkite-server`: the server, and the commands beside it.

use std::process::ExitCode;

use snowkite_server::{app, browser, cli};
use tokio::task::LocalSet;

/// Windows gives a main thread 1 MB, too little for the server: it runs on a thread with what macOS and Linux give.
const STACK: usize = 8 * 1024 * 1024;

/// Node raised the number of files it may hold open to all the system lets it: without that, a server started from a Mac's
/// terminal stops at a few hundred, with sessions, pages and watched folders each holding some.
#[cfg(unix)]
fn raise_open_files() {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: getrlimit writes the struct it is given
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return;
    }
    // macOS refuses what is past a limit of its own, which nothing says: the highest accepted is searched for, as Node does
    let (mut low, mut high) = (limit.rlim_cur, limit.rlim_max.min(1 << 20));
    while low < high {
        limit.rlim_cur = low + (high - low).div_ceil(2);
        // SAFETY: setrlimit reads the struct it is given
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) } == 0 {
            low = limit.rlim_cur;
        } else {
            high = limit.rlim_cur - 1;
        }
    }
}

fn main() -> ExitCode {
    #[cfg(unix)]
    raise_open_files();
    let server = match std::thread::Builder::new().name("main".to_owned()).stack_size(STACK).spawn(run) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("snowkite-server cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    // a panic was told as it happened, and ends the program as it does on a main thread
    server.join().unwrap_or_else(|_| ExitCode::from(101))
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("{}", snowkite_server::version());
        return ExitCode::SUCCESS;
    }
    // one thread: the server's state is shared without locks
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("snowkite-server cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let ended = LocalSet::new().block_on(&runtime, async move {
        match args.first().map(String::as_str) {
            Some("playwright-filter") => ExitCode::from(u8::try_from(browser::shared::playwright_filter(&args[1..]).await).unwrap_or(1)),
            Some("os-secret") => cli::os_secret(&args[1..]).await,
            Some("machine") => cli::machine(&args[1..]).await,
            _ => app::boot::serve(args).await,
        }
    });
    // what still runs on another thread (a read of the app's channel) does not hold the stop
    runtime.shutdown_background();
    ended
}
