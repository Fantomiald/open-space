//! server/notifier.ts: notifications when a session needs the user and no page of Atrium is in front: shown by the desktop
//! app when the server runs inside it, on macOS and Windows, or on macOS when the applet runs (scripts/macos-app.py), so
//! they carry its name and icon and a click opens that session; otherwise on macOS by osascript itself. Elsewhere, only
//! through the app.

use std::{path::Path, process::Stdio, time::Duration};

use shared::lists::{
    js::{head, squeeze},
    plain_formats::without_formats,
    session_names::display_name,
};
use shared::types::{AttentionKind, SessionInfo};
use tokio::{process::Command, task::spawn_local};

use crate::{
    base::environment::Environment,
    i18n::st,
    keys::app_port::{AppMessage, AppPort},
};

const APP_ID: &str = "local.open-space";
const TIMEOUT: Duration = Duration::from_secs(10);

/// The words of a notification: who and what, then what they said or ask (shortened).
pub fn notification_text(session: &SessionInfo, kind: &AttentionKind) -> (String, String) {
    let asked = session.permissions.first();
    let body = match kind {
        AttentionKind::Error => session.error.clone().unwrap_or_default(),
        AttentionKind::Finished => without_formats(&session.last_message),
        _ => asked
            .map(|prompt| prompt.questions.as_ref().and_then(|questions| questions.first()).map_or_else(|| prompt.detail.clone(), |question| question.question.clone()))
            .unwrap_or_default(),
    };
    let notifier = &st().notifier;
    let what = match kind {
        AttentionKind::Permission => notifier.permission,
        AttentionKind::Question => notifier.question,
        AttentionKind::Error => notifier.error,
        _ => notifier.finished,
    };
    (format!("{} {what}", display_name(&session.name, session.title.as_deref())), head(&squeeze(&body), 180))
}

/// Tells the user at this computer: a toast in the page in front, under the title when the text does not name it, else a
/// notification of the desktop.
pub fn tell_desk(title: &str, text: &str, page_in_front: bool, toast: impl FnOnce(&str), banner: impl FnOnce(&str, &str)) {
    if !page_in_front {
        banner(title, text);
    } else if text.contains(title) {
        toast(text);
    } else {
        toast(&format!("{title}: {text}"));
    }
}

/// The texts go as arguments, never inside the script, so nothing in them can be read as AppleScript; an app built before
/// it could show notifications refuses showNotification, and osascript shows it instead.
pub fn osascript_args(via_app: bool, title: &str, body: &str, session_id: &str) -> Vec<String> {
    let running = format!("    if application id \"{APP_ID}\" is running then");
    let tell = format!("      tell application id \"{APP_ID}\" to showNotification(item 1 of argv, item 2 of argv, item 3 of argv)");
    let shown = "  display notification (item 2 of argv) with title (item 1 of argv)";
    let script: &[&str] =
        if via_app { &["on run argv", "  try", &running, &tell, "      return", "    end if", "  end try", shown, "end run"] } else { &["on run argv", shown, "end run"] };
    let mut args: Vec<String> = script.iter().flat_map(|line| ["-e".to_owned(), (*line).to_owned()]).collect();
    args.extend([title, body, session_id].map(str::to_owned));
    args
}

/// Runs what shows a notification, 10 s at most; `log` is told when it could not.
pub async fn run_banner(program: &str, args: Vec<String>, log: impl FnOnce(&str)) {
    let run = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).status();
    match tokio::time::timeout(TIMEOUT, run).await {
        Ok(Ok(status)) if status.success() => {}
        Ok(Ok(status)) => log(&format!("notification failed: {status}")),
        Ok(Err(error)) => log(&format!("notification failed: {error}")),
        Err(_) => log("notification failed: no answer"),
    }
}

pub fn notify(app: Option<&AppPort>, environment: &Environment, session: &SessionInfo, kind: &AttentionKind, log: impl FnOnce(&str) + 'static) {
    let (title, body) = notification_text(session, kind);
    notify_text(app, environment, &title, &body, &session.id, log);
}

/// A notification of the desktop, about a session (a click opens it) or about Atrium itself (`session_id` ''). `app`: the
/// desktop app's channel when the server runs inside it.
pub fn notify_text(app: Option<&AppPort>, environment: &Environment, title: &str, body: &str, session_id: &str, log: impl FnOnce(&str) + 'static) {
    if let Some(app) = app {
        app.post(AppMessage::Notify { title: title.to_owned(), body: body.to_owned(), session_id: session_id.to_owned() });
        return;
    }
    if !cfg!(target_os = "macos") {
        return;
    }
    let applet = environment.get("HOME").is_some_and(|home| Path::new(home).join("Applications/Open Space.app").exists());
    let args = osascript_args(applet, title, body, session_id);
    spawn_local(run_banner("/usr/bin/osascript", args, log));
}
