//! `--open`: the page in a browser of this computer, unless one that was open comes back by itself.

use std::path::Path;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use tokio::process::Command;
use tokio::task::spawn_local;
use tokio::time::sleep;

use crate::app::hub::Hub;

/// An open tab retries every 2 s at most, so it is back within this delay; only then is a new one opened.
const OPEN_IF_ALONE_AFTER: Duration = Duration::from_secs(3);
const ARC: &str = "/Applications/Arc.app";
const IN_ARC: &str = include_str!("../../../../scripts/open-in-arc.applescript");

pub(super) async fn open_if_alone(hub: Rc<Hub>, open: impl FnOnce()) {
    sleep(OPEN_IF_ALONE_AFTER).await;
    if hub.pages().is_empty() && !hub.stopping() {
        open();
    }
}

/// With Arc installed, in its front window, reusing Snowkite's tab (scripts/open-in-arc.applescript; macOS asks once to let
/// the server control Arc); otherwise, or if that fails, in the default browser.
pub(super) fn open_page(link: &str, port: u32) {
    let link = link.to_owned();
    spawn_local(async move {
        if cfg!(target_os = "macos") && Path::new(ARC).exists() {
            let shown = Command::new("/usr/bin/osascript").args(["-e", IN_ARC, &link, &format!("http://127.0.0.1:{port}")]).stdin(Stdio::null()).status().await;
            if shown.is_ok_and(|status| status.success()) {
                return;
            }
        }
        let opener = match std::env::consts::OS {
            "macos" => "open",
            "windows" => "explorer",
            _ => "xdg-open",
        };
        // nothing to do when it cannot: the link is printed
        let _ = Command::new(opener).arg(&link).status().await;
    });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::time::{Instant, timeout};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn opens_a_page_only_when_no_tab_came_back_by_itself() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::app::tests::app(folder.path());
        let opened = Cell::new(false);
        let started = Instant::now();
        open_if_alone(app.hub.clone(), || opened.set(true)).await;
        assert!(opened.replace(false));
        assert_eq!(started.elapsed(), OPEN_IF_ALONE_AFTER);

        // one comes back meanwhile: none is opened
        tokio::task::LocalSet::new()
            .run_until(async {
                let open = open_if_alone(app.hub.clone(), || opened.set(true));
                let back = crate::app::tests::page(&app, crate::web::security::Principal::Master, false);
                let (_, _page) = tokio::join!(timeout(Duration::from_secs(10), open), back);
                assert!(!opened.get());
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn opens_none_while_the_server_stops() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::app::tests::app(folder.path());
        let opened = Cell::new(false);
        app.hub.stop();
        open_if_alone(app.hub.clone(), || opened.set(true)).await;
        assert!(!opened.get());
    }
}
