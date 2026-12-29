//! The filter around a fake Playwright server (a shell script) and a fake Snowkite that knows the session's keys.

use std::cell::RefCell;
use std::path::Path;
use std::process::Stdio;
use std::rc::Rc;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::{LocalSet, spawn_local};

use super::key_filter::run as filtered;
use crate::base::environment::Environment;

/// A Playwright server of its own: for a request, an answer and a snapshot file that show the key typed into a page.
const FAKE_SERVER: &str = r#"
cat >/dev/null
previous=; for arg; do [ "$previous" = --output-dir ] && dir=$arg; previous=$arg; done
# told by PLAYWRIGHT_MCP_OUTPUT_DIR instead, which the test does not put in the environment of the process
dir=${dir:-shots}
mkdir -p "$dir/deeper"
printf '%s\n' '- textbox "Password": hunter2-staging' '- textbox "Quoted": "say \"hi\""' > "$dir/page-1.yml"
printf 'hunter2-staging' > "$dir/shot.png"
printf 'hunter2-staging \377' > "$dir/deeper/console.LOG"
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"- textbox \"Password\": hunter2-staging\n- textbox \"Quoted\": \"say \\\"hi\\\"\""},{"type":"image","data":"iVBORw0KGgoabc","mimeType":"image/png"}]}}'
printf 'not json hunter2-staging'
exit 3
"#;

const HIDDEN: &str = "- textbox \"Password\": <secret>STAGING_PASSWORD</secret>\n- textbox \"Quoted\": \"<secret>GREETING</secret>\"";

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    LocalSet::new().block_on(&runtime, test);
}

async fn asked_of(stream: &mut TcpStream) -> (String, String) {
    let mut read = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&read).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length: ")?.parse::<usize>().ok()).unwrap_or(0);
            if body.len() >= length {
                return (head.to_owned(), body.to_owned());
            }
        }
        let mut chunk = [0; 2048];
        let count = stream.read(&mut chunk).await.unwrap();
        assert!(count > 0, "cut short");
        read.extend_from_slice(&chunk[..count]);
    }
}

fn hidden(text: &str) -> String {
    let quoted = text.replace("say \\\"hi\\\"", "<secret>GREETING</secret>");
    quoted.replace("say \"hi\"", "<secret>GREETING</secret>").replace("hunter2-staging", "<secret>STAGING_PASSWORD</secret>")
}

async fn snowkite_for(answers: usize, asked: Rc<RefCell<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/secrets/s/key", listener.local_addr().unwrap());
    spawn_local(async move {
        for _ in 0..answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (head, body) = asked_of(&mut stream).await;
            asked.borrow_mut().push(head);
            let texts: Vec<String> = serde_json::from_str(&body).unwrap();
            let body = json!(texts.iter().map(|text| hidden(text)).collect::<Vec<_>>()).to_string();
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
        }
    });
    endpoint
}

async fn snowkite(asked: Rc<RefCell<Vec<String>>>) -> String {
    snowkite_for(usize::MAX, asked).await
}

async fn through(folder: &Path, env: Environment, args: &[&str]) -> (i32, String) {
    let script = folder.join("fake-server.sh");
    std::fs::write(&script, FAKE_SERVER).unwrap();
    let project = folder.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut all = vec!["sh".to_owned(), script.display().to_string()];
    all.extend(args.iter().map(|arg| (*arg).to_owned()));
    let mut out = Vec::new();
    let (_keep, signals) = mpsc::unbounded_channel();
    let code = filtered(&all, &env, &project, Stdio::null(), &mut out, signals).await;
    (code, String::from_utf8(out).unwrap())
}

fn read(file: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned()
}

/// hides the keys in the server’s answers and in the files it writes, and keeps its exit code
#[test]
fn hides_the_keys_in_the_answers_and_files_and_keeps_the_exit_code() {
    run(async {
        let folder = tempfile::tempdir().unwrap();
        let asked = Rc::default();
        let env = Environment::from([("OPEN_SPACE_SECRETS".to_owned(), snowkite(Rc::clone(&asked)).await)]);
        let (code, stdout) = through(folder.path(), env, &[]).await;
        assert_eq!(code, 3);
        assert!(!stdout.contains("hunter2-staging") && !stdout.contains("say \\\"hi"), "{stdout}");
        let mut lines = stdout.lines();
        let answer: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        assert_eq!(answer["result"]["content"][0]["text"], HIDDEN);
        assert_eq!(lines.next(), Some("not json <secret>STAGING_PASSWORD</secret>"));
        assert!(stdout.ends_with('\n'));
        // a key this short is found by chance anywhere, and a picture's base64 is never touched
        assert_eq!(answer["result"]["content"][1]["data"], "iVBORw0KGgoabc");
        // Playwright's own default folder, given to it so that both agree on where its files are
        let files = folder.path().join("project/.playwright-mcp");
        assert_eq!(read(&files.join("page-1.yml")), format!("{HIDDEN}\n"));
        assert_eq!(read(&files.join("shot.png")), "hunter2-staging", "an image is left as it is");
        assert_eq!(read(&files.join("deeper/console.LOG")), "<secret>STAGING_PASSWORD</secret> \u{fffd}");
        let asked = asked.borrow();
        assert!(asked[0].starts_with("POST /secrets/s/key/hide HTTP/1.1\r\n") && !asked[0].to_lowercase().contains("origin:"), "{}", asked[0]);
    });
}

/// passes everything through outside Snowkite
#[test]
fn passes_everything_through_outside_snowkite() {
    run(async {
        let folder = tempfile::tempdir().unwrap();
        let (code, stdout) = through(folder.path(), Environment::new(), &[]).await;
        assert_eq!(code, 3);
        assert!(stdout.contains("hunter2-staging"));
    });
}

#[test]
fn writes_where_it_was_told_to_and_passes_on_when_snowkite_is_gone() {
    run(async {
        for (args, env) in [(vec!["--output-dir", "shots"], None), (vec![], Some("shots"))] {
            let folder = tempfile::tempdir().unwrap();
            let gone = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
            let mut vars = Environment::from([("OPEN_SPACE_SECRETS".to_owned(), format!("http://{gone}/secrets/s/key"))]);
            if let Some(dir) = env {
                vars.insert("PLAYWRIGHT_MCP_OUTPUT_DIR".to_owned(), dir.to_owned());
                let (code, stdout) = through(folder.path(), vars, &[]).await;
                assert_eq!(code, 3);
                assert!(stdout.contains("hunter2-staging"), "no key known: nothing to hide");
                continue;
            }
            let (code, _) = through(folder.path(), vars, &args).await;
            assert_eq!(code, 3);
            assert!(folder.path().join("project/shots/page-1.yml").exists());
            assert!(!folder.path().join("project/.playwright-mcp").exists(), "not told twice");
        }
    });
}

#[test]
fn says_how_it_is_called_and_why_a_server_did_not_start() {
    run(async {
        let mut out = Vec::new();
        for (args, code) in [(vec![], 2), (vec!["/nowhere/playwright".to_owned()], 1)] {
            let (_keep, signals) = mpsc::unbounded_channel();
            assert_eq!(filtered(&args, &Environment::new(), Path::new("."), Stdio::null(), &mut out, signals).await, code);
        }
        assert!(out.is_empty());
    });
}

#[test]
fn hands_a_signal_on_to_the_server_and_ends_with_it() {
    run(async {
        let folder = tempfile::tempdir().unwrap();
        let started = folder.path().join("started");
        let args = ["sh".to_owned(), "-c".to_owned(), format!("trap 'echo asked; exit 7' TERM; : > '{}'; while :; do sleep 0.05; done", started.display()), "sh".to_owned()];
        let (send, signals) = mpsc::unbounded_channel();
        spawn_local(async move {
            while !started.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            send.send(libc::SIGTERM).unwrap();
        });
        let mut out = Vec::new();
        let code = filtered(&args, &Environment::new(), folder.path(), Stdio::null(), &mut out, signals).await;
        assert_eq!((code, String::from_utf8(out).unwrap()), (7, "asked\n".to_owned()));
    });
}

/// A tool given a `filename` writes beside the project, not in the output folder, and its answer links to the file.
#[test]
fn hides_the_keys_in_a_file_written_where_the_call_named_it() {
    run(async {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("project");
        std::fs::create_dir_all(project.join("sub")).unwrap();
        std::fs::write(project.join("untouched.json"), "hunter2-staging").unwrap();
        std::fs::write(folder.path().join("outside.yml"), "hunter2-staging").unwrap();
        let script = r#"
printf 'hunter2-staging' > shot.yml; printf 'hunter2-staging' > sub/dump
printf 'hunter2-staging\377' > picture.png
answer() { printf '{"id":1,"result":{"content":[{"type":"text","text":"%s"}]}}\n' "$1"; }
answer '### Snapshot\n- [Snapshot](./shot.yml)\n- [Network](sub/dump)\n- [Screenshot](./picture.png)'
answer 'see [a](../outside.yml) and [b](https://site.example/x.json) and [c](missing.txt) and [d]('
"#;
        let env = Environment::from([("OPEN_SPACE_SECRETS".to_owned(), snowkite(Rc::default()).await)]);
        let args = ["sh".to_owned(), "-c".to_owned(), script.to_owned()];
        // a file of the project from long before, linked by a page
        let old = std::fs::File::options().write(true).open(project.join("untouched.json")).unwrap();
        old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
        let mut out = Vec::new();
        let (_keep, signals) = mpsc::unbounded_channel();
        assert_eq!(filtered(&args, &env, &project, Stdio::null(), &mut out, signals).await, 0);
        assert_eq!(read(&project.join("shot.yml")), "<secret>STAGING_PASSWORD</secret>");
        assert_eq!(read(&project.join("sub/dump")), "<secret>STAGING_PASSWORD</secret>");
        assert_eq!(std::fs::read(project.join("picture.png")).unwrap(), b"hunter2-staging\xff", "no text: left as it is");
        assert_eq!(read(&project.join("untouched.json")), "hunter2-staging", "nobody linked it");
        assert_eq!(read(&folder.path().join("outside.yml")), "hunter2-staging", "outside the project");
    });
}

#[test]
fn withholds_an_answer_it_cannot_hide_the_keys_of() {
    run(async {
        let folder = tempfile::tempdir().unwrap();
        let env = Environment::from([("OPEN_SPACE_SECRETS".to_owned(), snowkite_for(1, Rc::default()).await)]);
        let (code, stdout) = through(folder.path(), env, &[]).await;
        assert_eq!(code, 3);
        assert!(!stdout.contains("hunter2-staging") && !stdout.contains("say"), "{stdout}");
        let answer: Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!((&answer["id"], answer["result"].is_null()), (&json!(1), true));
        assert!(answer["error"]["message"].as_str().unwrap().contains("withheld"), "{answer}");
    });
}
