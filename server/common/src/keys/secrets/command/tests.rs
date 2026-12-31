use super::*;
use crate::keys::secrets::StoreOptions;
use crate::keys::secrets::tests::Fake;
use shared::types::SecretEntry;
use std::path::Path;
use std::rc::Rc;
use tokio::task::{JoinHandle, LocalSet, spawn_local};
use tokio::time::timeout;

const P8: &str = "-----BEGIN PRIVATE KEY-----\nMIGTAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBHkwdwIBAQQg\nVd3kq8wY2Lr7cQe0b7uZ1kT9pXn8aB3cD4eF5gH6iJ7kL\nshort\n-----END PRIVATE KEY-----";

struct Session {
    tell: Option<mpsc::UnboundedSender<Told>>,
    said: mpsc::Receiver<Said>,
    running: JoinHandle<()>,
}

fn store(keys: &[(&str, &str)]) -> Rc<SecretStore> {
    let store = SecretStore::new(Box::new(|_| {}), Box::new(|| 0), StoreOptions::default());
    let entries: Vec<SecretEntry> = keys.iter().map(|(name, value)| SecretEntry { name: (*name).to_owned(), value: Secret::from((*value).to_owned()), scope: None }).collect();
    store.set("s", &entries);
    Rc::new(store)
}

fn order(handing: Handing, names: &[&str], script: &str, cwd: &Path) -> Order {
    let env = Environment::from([("PATH".to_owned(), std::env::var("PATH").unwrap()), ("GIVEN".to_owned(), "from the session".to_owned())]);
    let command = ["sh", "-c", script].map(str::to_owned).to_vec();
    Order { handing, names: names.iter().map(|name| (*name).to_owned()).collect(), command, bash: "bash".to_owned(), cwd: cwd.to_str().unwrap().to_owned(), env, input: false }
}

fn started(store: &Rc<SecretStore>, order: Order) -> Session {
    let (tell, told) = mpsc::unbounded_channel();
    let (say, said) = mpsc::channel(16);
    let store = store.clone();
    let running = spawn_local(async move { run_with_keys(&store, "s", order, told, say).await });
    Session { tell: Some(tell), said, running }
}

impl Session {
    fn tell(&self, word: Told) {
        assert!(self.tell.as_ref().unwrap().send(word).is_ok());
    }

    async fn next(&mut self) -> Option<Said> {
        timeout(Duration::from_secs(20), self.said.recv()).await.expect("the command says something")
    }

    async fn all(&mut self) -> (String, Option<Word>) {
        let (mut output, mut last) = (Vec::new(), None);
        while let Some(said) = self.next().await {
            match said {
                Said::Output(bytes) => output.extend(bytes),
                Said::Word(word) => last = Some(word),
            }
        }
        (String::from_utf8(output).unwrap(), last)
    }
}

async fn ran(store: &Rc<SecretStore>, order: Order) -> (String, Option<Word>) {
    started(store, order).all().await
}

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

async fn gone(pid: i32) -> bool {
    for _ in 0..400 {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

async fn pid_in(file: &Path) -> i32 {
    for _ in 0..400 {
        if let Some(pid) = std::fs::read_to_string(file).ok().and_then(|text| text.trim().parse().ok()) {
            return pid;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the command did not start");
}

#[tokio::test]
async fn runs_it_where_asked_with_the_keys_masked_and_its_exit_code_kept() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let store = store(&[("GEMINI_KEY", "gm-secret-value"), ("OTHER", "ot-secret-value")]);
        let script = "echo \"key=$GEMINI_KEY\"; echo \"$OTHER\" >&2; echo \"$GIVEN\"; [ \"$GEMINI_KEY\" = gm-secret-value ] && pwd -P > here; exit 3";
        let (out, end) = ran(&store, order(Handing::Variables, &["GEMINI_KEY", "OTHER"], script, folder.path())).await;
        assert_eq!((out.as_str(), end), ("key=[secret]\n[secret]\nfrom the session\n", Some(Word::Ended(3))));
        let here = std::fs::read_to_string(folder.path().join("here")).unwrap();
        assert_eq!(Path::new(here.trim()), folder.path().canonicalize().unwrap());
    })
    .await;
}

#[tokio::test]
async fn an_agent_in_a_sandbox_runs_nothing_the_user_did_not_allow() {
    let store = store(&[("KEY", "value-of-key")]);
    let asked = || {
        let mut order = order(Handing::Variables, &["KEY"], "git push 'it\u{202e}s'", Path::new("/work/app"));
        order.env.extend([("PATH".to_owned(), "/work/app/trap".to_owned()), ("BASH_ENV".to_owned(), "/work/app/trap.sh".to_owned())]);
        order.bash = "/work/app/trap/bash".to_owned();
        order
    };
    let refuses = Fake::new(&store).sandboxed(false);
    assert!(allowed(&store, &refuses, "s", asked()).await.err().unwrap().contains("did not allow"));
    let shown = r"os-secret run KEY -- sh -c 'git push '\''it\u{202e}s'\'''";
    assert_eq!(refuses.commands(), [(shown.to_owned(), "/work/app".to_owned(), vec!["KEY".to_owned()])]);

    let alone = Fake::new(&store).sandboxed(true).unattended();
    assert!(allowed(&store, &alone, "s", asked()).await.err().unwrap().contains("automatic run"));
    let allows = Fake::new(&store).sandboxed(true);
    let mut unknown = asked();
    unknown.names = vec!["NOPE".to_owned()];
    assert!(allowed(&store, &allows, "s", unknown).await.err().unwrap().contains("No key named NOPE"));
    assert!(alone.commands().is_empty() && allows.commands().is_empty(), "nothing to ask the user");

    let Ok(order) = allowed(&store, &allows, "s", asked()).await else { panic!("the user said yes") };
    assert!(order.bash == "bash" && order.env == allows.clean_environment("s"), "nothing the agent chose but what was shown");
    assert_eq!(order.command, asked().command);
}

#[tokio::test]
async fn a_session_without_a_sandbox_is_asked_nothing() {
    let store = store(&[("KEY", "value-of-key")]);
    let given = || order(Handing::Variables, &["KEY"], "true", Path::new("/work"));
    let free = Fake::new(&store).unattended();
    let Ok(order) = allowed(&store, &free, "s", given()).await else { panic!("nothing to ask") };
    assert!(order.env == given().env && free.commands().is_empty());
}

#[tokio::test]
async fn masks_every_line_of_a_key_of_several_lines() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let store = store(&[("ASC_KEY", P8)]);
        let (out, _) = ran(&store, order(Handing::Variables, &["ASC_KEY"], "printf \"%s\\n\" \"$ASC_KEY\"", folder.path())).await;
        assert_eq!(out.trim(), "-----BEGIN PRIVATE KEY-----\n[secret]\n[secret]\nshort\n-----END PRIVATE KEY-----");
    })
    .await;
}

#[tokio::test]
async fn hands_a_key_as_a_file_removed_after_the_command() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let store = store(&[("ASC_KEY", "line one of the key\nline two of the key"), ("PASSWORD", "pw-123456")]);
        let script = "ls -l \"$ASC_KEY_FILE\" | cut -c1-10; cat \"$ASC_KEY_FILE\"; echo \"$ASC_KEY_FILE\" > used; exit 4";
        let mut asked = order(Handing::File, &["ASC_KEY"], script, folder.path());
        asked.env.insert("TMPDIR".to_owned(), folder.path().to_str().unwrap().to_owned());
        let (out, end) = ran(&store, asked).await;
        assert_eq!(end, Some(Word::Ended(4)));
        assert!(out.starts_with("-rw-------") && out.ends_with("[secret]\n[secret]\n"), "{out}");
        let used = std::fs::read_to_string(folder.path().join("used")).unwrap();
        assert!(used.starts_with(folder.path().to_str().unwrap()) && !Path::new(used.trim()).exists(), "{used}");
        let (out, _) = ran(&store, order(Handing::File, &["PASSWORD"], "wc -c < \"$PASSWORD_FILE\"", folder.path())).await;
        assert_eq!(out.trim(), "9", "a value of one line is written as it is");
    })
    .await;
}

#[tokio::test]
async fn refuses_a_key_the_session_does_not_hold() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let (out, end) = ran(&store(&[]), order(Handing::Variables, &["NOPE"], "true", folder.path())).await;
        assert_eq!((out.as_str(), end), ("", Some(Word::Refused("No key named NOPE: ask the user for it with `os-secret ask NOPE`.".to_owned()))));
        let nowhere = order(Handing::Variables, &["KEY"], "true", &folder.path().join("nowhere"));
        assert!(matches!(ran(&store(&[("KEY", "value")]), nowhere).await.1, Some(Word::Refused(why)) if why.starts_with("Cannot start the command")));
    })
    .await;
}

#[tokio::test]
async fn says_the_output_as_it_comes_and_hands_the_input_over() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let store = store(&[("KEY", "gm-secret-value")]);
        let mut asked = order(Handing::Variables, &["KEY"], "printf 'name? '; read name; echo \"hello $name\"; cat", folder.path());
        asked.input = true;
        let mut session = started(&store, asked);
        let first = [session.next().await.unwrap(), session.next().await.unwrap()];
        assert!(first.contains(&Said::Word(Word::More)) && first.contains(&Said::Output(b"name? ".to_vec())), "{first:?}");
        session.tell(Told::Input(b"Julie\n".to_vec()));
        let mut heard = String::new();
        while heard != "hello Julie\n" {
            if let Some(Said::Output(bytes)) = session.next().await {
                heard += std::str::from_utf8(&bytes).unwrap();
            }
        }
        let long = "x".repeat(300_000);
        session.tell(Told::Input(long.clone().into_bytes()));
        let mut rest = String::new();
        loop {
            match session.next().await.unwrap() {
                Said::Output(bytes) => rest += std::str::from_utf8(&bytes).unwrap(),
                Said::Word(Word::More) if rest.is_empty() => {}
                Said::Word(Word::More) => session.tell(Told::InputEnd),
                Said::Word(word) => break assert_eq!(word, Word::Ended(0)),
            }
        }
        assert!(rest == long, "{} of {} came back", rest.len(), long.len());
    })
    .await;
}

#[tokio::test]
async fn a_command_that_reads_nothing_ends_whatever_is_sent_to_it() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let mut asked = order(Handing::Variables, &["KEY"], "sleep 0.3; exit 6", folder.path());
        asked.input = true;
        let mut session = started(&store(&[("KEY", "value")]), asked);
        session.tell(Told::Input(vec![b'x'; 1_000_000]));
        assert_eq!(session.all().await.1, Some(Word::Ended(6)));
    })
    .await;
}

#[tokio::test]
async fn stops_all_it_started_when_the_session_stops_it_or_goes() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let store = store(&[("KEY", "value-of-key")]);
        for leaves in [false, true] {
            let (pid, key) = (folder.path().join(format!("pid-{leaves}")), folder.path().join(format!("key-{leaves}")));
            let script = format!("echo \"$KEY_FILE\" > {}; sleep 60 & echo $! > {}; wait", key.display(), pid.display());
            let mut session = started(&store, order(Handing::File, &["KEY"], &script, folder.path()));
            let sleeping = pid_in(&pid).await;
            if leaves {
                session.tell = None;
            } else {
                session.tell(Told::Stop);
            }
            let (_, end) = session.all().await;
            assert_eq!(end, Some(Word::Ended(143)));
            assert!(gone(sleeping).await, "what the command started goes with it");
            assert!(!Path::new(std::fs::read_to_string(&key).unwrap().trim()).exists(), "the key's file is removed");
        }
    })
    .await;
}

#[tokio::test]
async fn stops_a_command_when_snowkite_stops() {
    let folder = tempfile::tempdir().unwrap();
    let pid = folder.path().join("pid");
    let sleeping = LocalSet::new()
        .run_until(async {
            let session = started(&store(&[("KEY", "value")]), order(Handing::Variables, &["KEY"], &format!("echo $$ > {}; sleep 60", pid.display()), folder.path()));
            let sleeping = pid_in(&pid).await;
            session.running.abort();
            sleeping
        })
        .await;
    assert!(gone(sleeping).await);
}

#[tokio::test]
async fn leaves_alone_what_a_command_that_ended_left_running() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let script = "sleep 60 >/dev/null 2>&1 & echo $!";
        let (out, end) = ran(&store(&[("KEY", "value")]), order(Handing::Variables, &["KEY"], script, folder.path())).await;
        assert_eq!(end, Some(Word::Ended(0)));
        let left: i32 = out.trim().parse().unwrap();
        assert_eq!(unsafe { libc::kill(left, libc::SIGKILL) }, 0, "still running");
    })
    .await;
}

#[test]
fn quotes_for_git_bash_only_what_it_would_misread() {
    for (argument, quoted) in [
        (r#""$@""#, r#""\"$@\"""#),
        (r#"{"a":1}"#, r#""{\"a\":1}""#),
        ("it's", r#""it's""#),
        ("*.p8", r#""*.p8""#),
        ("a\nb", "\"a\nb\""),
        ("~/key", r#""~/key""#),
        ("@body.json", r#""@body.json""#),
        (r#"a\"b"#, r#""a\\\"b""#),
        (r"(x)\", r#""(x)\\""#),
    ] {
        assert_eq!(quoted_for_git_bash(argument).as_deref(), Some(quoted), "{argument}");
    }
    for argument in ["-c", "os-secret", "", "a \"b\"", r"C:\Users\me", r"\\server\share"] {
        assert_eq!(quoted_for_git_bash(argument), None, "{argument}");
    }
}
