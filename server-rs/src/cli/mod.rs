//! Commands of the program beside the server.

use std::process::ExitCode;

/// `atrium-server machine …`, what Settings > Devices does for a computer with no screen.
pub async fn machine(_args: &[String]) -> ExitCode {
    eprintln!("atrium-server machine is not there yet: `npm run machine` does it.");
    ExitCode::FAILURE
}
