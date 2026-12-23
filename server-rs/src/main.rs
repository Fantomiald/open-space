//! The program, `atrium-server`.

use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args().skip(1).eq(["--version"]) {
        println!("{}", atrium_server::version());
        return ExitCode::SUCCESS;
    }
    eprintln!("atrium-server does not serve yet: only --version works. `npm start` runs the server.");
    ExitCode::FAILURE
}
