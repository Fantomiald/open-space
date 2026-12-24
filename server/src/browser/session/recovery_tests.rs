//! The old `browser-recovery.test.ts`

use std::cell::Cell;
use std::rc::Rc;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use super::recovery::{close_browser_profile, owns_browser, windows_arguments};

/// Windows browser recovery matches the exact executable, profile and headless launch
#[test]
fn matches_the_exact_executable_profile_and_launch() {
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let profile = r"D:\Office O'Brien & 100%\browsers\s1";
    let command = format!(r#""{chrome}" --headless=new --remote-debugging-port=0 "--user-data-dir={profile}" about:blank"#);
    assert!(owns_browser(&command, chrome, profile, chrome));
    assert!(owns_browser(&command, &chrome.to_lowercase(), &profile.to_lowercase(), chrome));
    assert!(!owns_browser(&command, chrome, &format!("{profile}-other"), chrome));
    assert!(!owns_browser(&command.replace("--headless=new", ""), chrome, profile, chrome));
    assert!(!owns_browser(&command, r"C:\other\chrome.exe", profile, chrome));
    assert!(!owns_browser(&command.replace("--remote-debugging-port=0", "--remote-debugging-port=9222"), chrome, profile, chrome));
    assert_eq!(windows_arguments(r#""C:\Program Files\app.exe" "a b" "" tail"#), [r"C:\Program Files\app.exe", "a b", "", "tail"]);
    assert_eq!(windows_arguments(r#"app "--user-data-dir=D:\profile with spaces\\""#), ["app", r"--user-data-dir=D:\profile with spaces\"]);
}

/// browser recovery verifies the profile before asking the debug endpoint to close
#[tokio::test]
async fn verifies_the_profile_before_closing() {
    let folder = tempfile::tempdir().unwrap();
    let profile = folder.path().to_str().unwrap().to_owned();
    let chrome = r"C:\Chrome\chrome.exe";
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    let matches = Rc::new(Cell::new(false));
    let closed = Rc::new(Cell::new(0));
    tokio::task::LocalSet::new()
        .run_until(async {
            let (matches_there, closed_there, there) = (matches.clone(), closed.clone(), profile.clone());
            tokio::task::spawn_local(async move {
                while let Ok((stream, _)) = server.accept().await {
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    while let Some(Ok(Message::Text(text))) = socket.next().await {
                        let request: serde_json::Value = serde_json::from_str(&text).unwrap();
                        if request["method"] == "Browser.getBrowserCommandLine" {
                            let folder = if matches_there.get() { there.clone() } else { format!("{there}-other") };
                            let answer = json!({ "id": request["id"], "result": { "arguments": [chrome, "--headless=new", "--remote-debugging-port=0", format!("--user-data-dir={folder}")] } });
                            socket.send(Message::text(answer.to_string())).await.unwrap();
                        } else if request["method"] == "Browser.close" {
                            closed_there.set(closed_there.get() + 1);
                            socket.close(None).await.ok();
                        }
                    }
                }
            });
            std::fs::write(folder.path().join("DevToolsActivePort"), format!("{port}\n/devtools/browser/test-id\n")).unwrap();
            assert!(!close_browser_profile(folder.path(), chrome).await);
            assert_eq!(closed.get(), 0, "never close a different profile even if its endpoint was left in this folder");
            matches.set(true);
            assert!(close_browser_profile(folder.path(), chrome).await);
            assert_eq!(closed.get(), 1);
        })
        .await;
}
