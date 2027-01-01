use std::{
    cell::RefCell,
    io,
    sync::{Arc, Mutex},
};

use serde_json::{Value, json};
use shared::types::{AttentionKind, SessionInfo};

use super::{PERMISSION, local, prompt, session};
use crate::devices::push::notifier::*;
use crate::keys::app_port::AppPort;

fn lina(changes: Value) -> SessionInfo {
    let mut base = json!({ "id": "s", "name": "Lina", "state": "wait", "permissions": [] });
    base.as_object_mut().unwrap().extend(changes.as_object().cloned().unwrap());
    session(base)
}

#[derive(Clone, Default)]
struct Pipe(Arc<Mutex<Vec<u8>>>);

impl io::Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// forwards notifications to the app on every platform
#[tokio::test]
async fn forwards_notifications_to_the_app() {
    local(async {
        let pipe = Pipe::default();
        let (app, _news) = AppPort::new(io::empty(), pipe.clone());
        notify(Some(&app), &Default::default(), &lina(json!({ "lastMessage": "Terminé" })), &AttentionKind::Finished, |_| panic!("nothing to say"));
        app.flush().await;
        let written = pipe.0.lock().unwrap().clone();
        assert_eq!(serde_json::from_slice::<Value>(&written).unwrap(), json!({ "t": "notify", "title": "Lina a terminé", "body": "Terminé", "sessionId": "s" }));
    })
    .await;
}

/// gives a notice of Snowkite to the page in front, else to the desktop, never to neither
#[test]
fn gives_a_notice_to_the_page_in_front_else_to_the_desktop() {
    let told = RefCell::new(Vec::new());
    let tell = |title: &str, text: &str, in_front| {
        tell_desk(title, text, in_front, |text| told.borrow_mut().push(format!("toast {text}")), |title, body| told.borrow_mut().push(format!("banner {title} | {body}")));
    };
    tell("Recap", "Automation \"Recap\": it failed.", false);
    tell("Recap", "Automation \"Recap\": it failed.", true);
    tell("Mobile app", "Zoe: KO", true);
    assert_eq!(*told.borrow(), ["banner Recap | Automation \"Recap\": it failed.", "toast Automation \"Recap\": it failed.", "toast Mobile app: Zoe: KO"]);
}

/// says who and what, then what they said or ask, on one short line
#[test]
fn says_who_and_what_on_one_short_line() {
    let (title, body) = notification_text(&lina(json!({ "lastMessage": "Fait.\n\nLes tests passent." })), &AttentionKind::Finished);
    assert_eq!((title.as_str(), body.as_str()), ("Lina a terminé", "Fait. Les tests passent."));
    let asks = lina(json!({ "state": "perm", "permissions": [prompt(json!({ "requestId": "r" }))] }));
    assert_eq!(notification_text(&asks, &PERMISSION).1, "npm test");
    let question = prompt(json!({ "tool": "AskUserQuestion", "detail": "", "questions": [{ "question": "Lequel ?", "header": "Choix", "multiSelect": false, "options": [] }] }));
    let (title, body) = notification_text(&lina(json!({ "state": "perm", "permissions": [question] })), &AttentionKind::Question);
    assert_eq!((title.as_str(), body.as_str()), ("Lina te pose une question", "Lequel ?"));
    assert_eq!(notification_text(&lina(json!({ "lastMessage": "x".repeat(500) })), &AttentionKind::Finished).1.len(), 180);
    assert_eq!(notification_text(&lina(json!({ "title": "Panier", "error": "code\n 1" })), &AttentionKind::Error).1, "code 1");
}

#[test]
fn gives_osascript_the_texts_as_arguments_never_inside_the_script() {
    let hostile = "\" & (do shell script \"id\") & \"";
    for via_app in [true, false] {
        let args = osascript_args(via_app, hostile, "-e", "s1");
        assert_eq!(args[args.len() - 3..], [hostile, "-e", "s1"]);
        let script = &args[..args.len() - 3];
        assert!(script.chunks(2).all(|pair| pair[0] == "-e" && pair[1] != hostile));
        assert_eq!(script.iter().any(|line| line.contains("local.open-space")), via_app);
        assert_eq!(script.last().unwrap(), "end run");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn says_so_when_the_desktop_refuses_the_notification() {
    let said = RefCell::new(Vec::new());
    run_banner("false", Vec::new(), |message| said.borrow_mut().push(message.to_owned())).await;
    run_banner("true", Vec::new(), |message| said.borrow_mut().push(message.to_owned())).await;
    run_banner("/nowhere/osascript", Vec::new(), |message| said.borrow_mut().push(message.to_owned())).await;
    let said = said.borrow();
    assert_eq!(said.len(), 2);
    assert!(said.iter().all(|message| message.starts_with("notification failed: ")), "{said:?}");
}
