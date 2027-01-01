//! The one way a script runs, for a step of a pipeline and for a trigger. Its folder and its keys are
//! checked at each run, the keys go in the environment and the input on stdin (never in the command's text), and what it
//! wrote comes back with those keys masked. The command itself runs like a "!" command (shell.rs), with a time limit of
//! its own.

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

use fancy_regex::Regex;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use shared::automation::scripts::MAX_SCRIPT_OUTPUT;
use shared::lists::redact::mask_known;
use shared::types::{Num, Script, ScriptOutcome, SecretEntry};
use tokio::sync::watch;
use tokio::task::spawn_local;

use crate::base::environment::Environment;
use crate::base::text;
use crate::scripts::shell::{ShellOptions, ShellResult, ShellRunner, Stops};

/// Whose script runs, which says what keys it may have: a trigger's, or a pipeline run's.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptOwner {
    Trigger(String),
    Run(String),
}

/// `keys` of the script: names only, their values are asked for at each run. `stop` stops the script and what it started.
pub struct ScriptRequest {
    pub script: Script,
    pub cwd: String,
    pub input: Option<String>,
    pub stop: Option<watch::Receiver<bool>>,
    pub owner: ScriptOwner,
}

/// `outcome.output`: both streams as they came; `stdout` apart.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptResult {
    pub outcome: ScriptOutcome,
    pub stdout: String,
}

/// Nothing was started: the folder is not allowed, or a key the script asks for is not there.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptRefused {
    Folder(String),
    Key(String),
    /// a key linked to the trigger that can no longer be given: why
    Linked(String),
}

impl fmt::Display for ScriptRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Folder(cwd) => write!(f, "The script's folder is gone or not one of the allowed folders: {cwd}"),
            Self::Key(name) => write!(f, "The script needs the key {name}, and there is none to give it."),
            Self::Linked(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ScriptRefused {}

pub trait ScriptHost {
    /// the real path of a folder of the allowed roots, otherwise None (files/guard)
    fn allowed_folder(&self, cwd: &str) -> Option<PathBuf>;
    /// the saved keys this owner may use in this folder; more than the names asked for is fine. An error: why one the
    /// user chose for it cannot be given, and nothing runs.
    fn keys_of(&self, owner: &ScriptOwner, names: &[String], cwd: &Path) -> Result<Vec<SecretEntry>, String>;
}

pub trait RunScript {
    fn run(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>>;
}

pub struct Scripts {
    shell: Rc<dyn ShellRunner>,
    host: Rc<dyn ScriptHost>,
    quitting: watch::Sender<bool>,
    /// how many run
    running: watch::Sender<usize>,
}

/// One script counted as running, for as long as this is kept.
struct Running(watch::Sender<usize>);

impl Running {
    fn count(running: &watch::Sender<usize>) -> Self {
        running.send_modify(|count| *count += 1);
        Self(running.clone())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

impl Scripts {
    pub fn new(shell: Rc<dyn ShellRunner>, host: Rc<dyn ScriptHost>) -> Self {
        Self { shell, host, quitting: watch::Sender::new(false), running: watch::Sender::new(0) }
    }

    /// Stops every running script and resolves once they ended; none starts after it (Snowkite is quitting).
    pub async fn stop_all(&self) {
        self.quitting.send_replace(true);
        // it cannot fail: the sender is here
        let _ = self.running.subscribe().wait_for(|count| *count == 0).await;
    }

    /// The keys the script asks for, as environment variables; an error when one is missing, naming it and never a value.
    fn environment_of(&self, request: &ScriptRequest, folder: &Path) -> Result<Environment, ScriptRefused> {
        let keys = &request.script.keys;
        let saved = if keys.is_empty() { Vec::new() } else { self.host.keys_of(&request.owner, keys, folder).map_err(ScriptRefused::Linked)? };
        keys.iter()
            .map(|name| {
                let value = saved.iter().find(|entry| entry.name == *name).map(|entry| entry.value.expose());
                // a NUL character cannot be in a variable
                let value = value.filter(|value| !value.is_empty() && !value.contains('\0')).ok_or_else(|| ScriptRefused::Key(name.clone()))?;
                Ok((name.clone(), value.to_owned()))
            })
            .collect()
    }

    /// Checks the folder and the keys, then starts the command: all before anything is waited for.
    fn start(&self, request: ScriptRequest) -> Result<LocalBoxFuture<'static, ScriptResult>, ScriptRefused> {
        let Some(folder) = self.host.allowed_folder(&request.cwd) else { return Err(ScriptRefused::Folder(request.cwd)) };
        let env = self.environment_of(&request, &folder)?;
        let stops: Stops = [self.quitting.subscribe()].into_iter().chain(request.stop).collect();
        if stops.iter().any(|stop| *stop.borrow()) {
            let outcome = ScriptOutcome { code: None, ms: Num(0.0), output: String::new(), timed_out: false, stopped: true };
            return Ok(ready(ScriptResult { outcome, stdout: String::new() }).boxed_local());
        }
        let keys: Vec<String> = env.values().cloned().collect();
        // a time that is none ends at once, as a timer of Node does
        let timeout = Duration::try_from_secs_f64(request.script.minutes.0 * 60.0).unwrap_or_default();
        let running = Running::count(&self.running);
        let options = ShellOptions { input: Some(request.input.unwrap_or_default()), timeout: Some(timeout), env };
        let result = self.shell.run(&request.script.command, &folder, stops, Some(options));
        // a task of its own: `stop_all` waits for the script even when its caller no longer does
        let task = spawn_local(async move {
            let result = result.await;
            drop(running);
            result_of(result, &keys)
        });
        Ok(async move { task.await.expect("a script's task ends with its result") }.boxed_local())
    }
}

impl RunScript for Scripts {
    fn run(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>> {
        match self.start(request) {
            Ok(result) => result.map(Ok).boxed_local(),
            Err(refused) => ready(Err(refused)).boxed_local(),
        }
    }
}

fn result_of(result: ShellResult, keys: &[String]) -> ScriptResult {
    // a script that was stopped has no exit code, even if it then exited by itself: 0 would read as a success
    let code = result.code.filter(|_| !result.timed_out && !result.stopped).map(|code| Num(f64::from(code)));
    let outcome = ScriptOutcome { code, ms: Num(result.ms as f64), output: clean(&result.output, keys), timed_out: result.timed_out, stopped: result.stopped && !result.timed_out };
    ScriptResult { outcome, stdout: clean(&result.stdout, keys) }
}

/// The longest a key can be written in a text: as it is, in an address, in a JSON string or in base64 (lists/redact.rs).
fn written_length(value: &str) -> usize {
    let in_address = value.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) { 1 } else { 3 }).sum::<usize>();
    let quoted = text::len(&serde_json::Value::from(value).to_string());
    in_address.max(quoted).max(value.len().div_ceil(3) * 4)
}

/// What may be kept and shown of a stream: no control sequence, none of the keys, the last characters.
pub fn clean(said: &str, keys: &[String]) -> String {
    let masked = mask_known(&without_controls(said), keys, true);
    // the runner cut the start of a long output ("…"), maybe inside a key: what is left of that one goes too. After the
    // masking, so that this cut cannot split a whole key
    let from = if said.starts_with('…') { keys.iter().map(|key| written_length(key)).max().unwrap_or(0) } else { 0 };
    let kept = text::slice(&masked, from as i64, None);
    text::slice(&kept, -(MAX_SCRIPT_OUTPUT as i64), None)
}

/// `stripVTControlCharacters` of Node, with its pattern (MIT, after ansi-regex).
fn without_controls(said: &str) -> Cow<'_, str> {
    static CONTROL: LazyLock<Regex> = LazyLock::new(|| {
        // a sequence ends with BEL, ESC \ or ST
        let end = r"(?:\x07|\x1B\\|\x{9C})";
        let part = r"[-a-zA-Z0-9/#&.:=?%@~_]";
        let text = format!(r"(?:(?:;{part}+)*|[a-zA-Z0-9]+(?:;{part}*)*)?{end}");
        let code = r"(?:[0-9]{1,4}(?:;[0-9]{0,4})*)?[0-9A-PR-TZcf-nq-uy=><~]";
        Regex::new(&format!(r"[\x1B\x{{9B}}][\[\]()\#;?]*(?:{text}|{code})")).expect("a pattern of this code")
    });
    CONTROL.replace_all(said, "")
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use shared::automation::scripts::condition_of;
    use shared::lists::redact::MASK;
    use shared::types::ScriptCondition;
    use tokio::task::LocalSet;
    use tokio::time::sleep;

    use super::*;
    use crate::files::guard::paths::{real_path, resolve_allowed_directory};
    use crate::scripts::shell::Shell;
    #[cfg(unix)]
    use crate::scripts::testing::alive_after_a_while;
    use crate::scripts::testing::node;

    const TOKEN: &str = "tk_Test-0123456789abcdefghijklmnopqrstuv";

    struct Host {
        root: PathBuf,
        saved: Vec<(&'static str, String)>,
        refusal: RefCell<Option<String>>,
        asked: RefCell<Vec<(ScriptOwner, Vec<String>, PathBuf)>>,
    }

    impl ScriptHost for Host {
        fn allowed_folder(&self, cwd: &str) -> Option<PathBuf> {
            resolve_allowed_directory(cwd, std::slice::from_ref(&self.root), "/nowhere")
        }

        fn keys_of(&self, owner: &ScriptOwner, names: &[String], cwd: &Path) -> Result<Vec<SecretEntry>, String> {
            self.asked.borrow_mut().push((owner.clone(), names.to_vec(), cwd.to_owned()));
            if let Some(why) = self.refusal.borrow().clone() {
                return Err(why);
            }
            Ok(self.saved.iter().map(|(name, value)| SecretEntry { name: (*name).to_owned(), value: value.clone().into(), scope: None }).collect())
        }
    }

    /// The scripts of a folder of its own, with `root/work` to run in and `outside` next to the root.
    struct Setup {
        scripts: Scripts,
        host: Rc<Host>,
        base: PathBuf,
        work: PathBuf,
        _folder: tempfile::TempDir,
    }

    fn set_up_with(saved: &[(&'static str, &str)]) -> Setup {
        let folder = tempfile::tempdir().unwrap();
        let base = real_path(folder.path()).unwrap();
        let (root, work) = (base.join("root"), base.join("root").join("work"));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        let mut environment = crate::base::environment::current();
        environment.retain(|name, _| ["PATH", "ComSpec", "SystemRoot"].iter().any(|kept| name.eq_ignore_ascii_case(kept)));
        environment.insert("SHELL".to_owned(), "/bin/sh".to_owned());
        let host = Rc::new(Host { root, saved: saved.iter().map(|(name, value)| (*name, (*value).to_owned())).collect(), refusal: RefCell::default(), asked: RefCell::default() });
        let scripts = Scripts::new(Rc::new(Shell::new(environment)), host.clone());
        Setup { scripts, host, base, work, _folder: folder }
    }

    fn set_up() -> Setup {
        set_up_with(&[("TOKEN", TOKEN), ("OTHER", "other-value")])
    }

    impl Setup {
        fn request(&self, command: &str) -> ScriptRequest {
            ScriptRequest {
                script: Script { command: command.to_owned(), minutes: Num(1.0), keys: Vec::new() },
                cwd: self.work.to_string_lossy().into_owned(),
                input: None,
                stop: None,
                owner: ScriptOwner::Run("r1".to_owned()),
            }
        }

        fn with_keys(&self, command: &str, keys: &[&str]) -> ScriptRequest {
            let mut request = self.request(command);
            request.script.keys = keys.iter().map(|&key| key.to_owned()).collect();
            request
        }

        #[cfg(unix)]
        fn timed(&self, command: &str, minutes: f64) -> ScriptRequest {
            let mut request = self.request(command);
            request.script.minutes = Num(minutes);
            request
        }

        fn inside(&self, command: &str, cwd: &Path) -> ScriptRequest {
            ScriptRequest { cwd: cwd.to_string_lossy().into_owned(), ..self.request(command) }
        }

        fn node(&self, name: &str, code: &str) -> String {
            node(&self.base, name, code)
        }

        async fn run(&self, request: ScriptRequest) -> ScriptResult {
            self.scripts.run(request).await.expect("a script that starts")
        }

        async fn refused(&self, request: ScriptRequest) -> ScriptRefused {
            let refused = self.scripts.run(request).await.expect_err("a refusal");
            assert!(!refused.to_string().contains(TOKEN), "{refused}");
            refused
        }
    }

    async fn local(test: impl Future<Output = ()>) {
        LocalSet::new().run_until(test).await;
    }

    #[cfg(unix)]
    fn stop_after(request: &mut ScriptRequest, after: u64) {
        let (sender, receiver) = watch::channel(false);
        request.stop = Some(receiver);
        spawn_local(async move {
            sleep(Duration::from_millis(after)).await;
            sender.send_replace(true);
        });
    }

    fn said(result: &ScriptResult) -> (Option<f64>, bool, bool) {
        (result.outcome.code.map(|code| code.0), result.outcome.timed_out, result.outcome.stopped)
    }

    /// gives the input on stdin as it is, never in the command
    #[cfg(unix)]
    #[tokio::test]
    async fn gives_the_input_on_stdin_as_it_is() {
        local(async {
            let set = set_up();
            let input = "$(touch x)\"; exit 9";
            let result = set.run(ScriptRequest { input: Some(input.to_owned()), ..set.request("cat") }).await;
            assert_eq!((said(&result).0, result.stdout.as_str(), result.outcome.output.as_str()), (Some(0.0), input, input));
            assert!(!set.work.join("x").exists());
        })
        .await;
    }

    /// ends the input at once when there is none
    #[tokio::test]
    async fn ends_the_input_at_once_when_there_is_none() {
        local(async {
            let set = set_up();
            let code = "let read = ''; process.stdin.on('data', (chunk) => { read += chunk; }).on('end', () => process.stdout.write(JSON.stringify([read])));";
            let result = set.run(set.request(&set.node("empty", code))).await;
            assert_eq!((said(&result).0, result.stdout.as_str()), (Some(0.0), "[\"\"]"));
        })
        .await;
    }

    /// tells nothing to do from an error by the exit code
    #[tokio::test]
    async fn tells_nothing_to_do_from_an_error() {
        local(async {
            let set = set_up();
            let mut verdicts = Vec::new();
            for code in [0, 118, 1, 77, 127] {
                let command = if cfg!(windows) { format!("exit /b {code}") } else { format!("exit {code}") };
                verdicts.push(condition_of(&set.run(set.request(&command)).await.outcome));
            }
            use ScriptCondition::{Error, Go, Nothing};
            assert_eq!(verdicts, [Go, Nothing, Error, Error, Error]);
        })
        .await;
    }

    /// is an error out of time, with no code even from a script that then exits 0
    #[cfg(unix)]
    #[tokio::test]
    async fn is_an_error_out_of_time_with_no_code() {
        local(async {
            let set = set_up();
            let result = set.run(set.timed("trap 'exit 0' TERM; sleep 30 & wait", 0.02)).await;
            assert_eq!(said(&result), (None, true, false));
            assert_eq!(condition_of(&result.outcome), ScriptCondition::Error);
            assert!(result.outcome.ms.0 < 5000.0);
        })
        .await;
    }

    /// stops when its signal says so, with what it started
    #[cfg(unix)]
    #[tokio::test]
    async fn stops_when_its_signal_says_so() {
        local(async {
            let set = set_up();
            let mut request = set.request("sleep 30 & echo $!; wait");
            stop_after(&mut request, 1000);
            let result = set.run(request).await;
            assert_eq!(said(&result), (None, false, true));
            assert_eq!(condition_of(&result.outcome), ScriptCondition::Error);
            assert!(!alive_after_a_while(result.stdout.parse().unwrap()).await);
        })
        .await;
    }

    /// kills the background process of a script out of time
    #[cfg(unix)]
    #[tokio::test]
    async fn kills_the_background_process_of_a_script_out_of_time() {
        local(async {
            let set = set_up();
            let result = set.run(set.timed("sleep 30 & echo $!; wait", 0.02)).await;
            assert!(result.outcome.timed_out);
            assert!(!alive_after_a_while(result.stdout.parse().unwrap()).await);
        })
        .await;
    }

    /// starts nothing when stopped before it began
    #[tokio::test]
    async fn starts_nothing_when_stopped_before_it_began() {
        local(async {
            let set = set_up();
            let (_sender, receiver) = watch::channel(true);
            let result = set.run(ScriptRequest { stop: Some(receiver), ..set.request("echo ran > marker-early") }).await;
            assert_eq!((said(&result), result.outcome.output.as_str()), ((None, false, true), ""));
            sleep(Duration::from_millis(200)).await;
            assert!(!set.work.join("marker-early").exists());
        })
        .await;
    }

    /// A folder that leads elsewhere: a link, a junction on Windows, which asks for no right.
    fn link(target: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, at).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(target).status().unwrap().success());
    }

    /// starts nothing in a folder out of the roots, checked again at each run
    #[tokio::test]
    async fn starts_nothing_in_a_folder_out_of_the_roots() {
        local(async {
            let set = set_up();
            let (marker, outside, linked) = ("echo ran > marker", set.base.join("outside"), set.host.root.join("linked"));
            for cwd in [&outside, &set.host.root.join("missing")] {
                let refused = set.refused(set.inside(marker, cwd)).await;
                assert!(matches!(&refused, ScriptRefused::Folder(folder) if Path::new(folder) == cwd), "{refused:?}");
            }
            std::fs::create_dir(&linked).unwrap();
            let fine = if cfg!(windows) { "exit /b 0" } else { "exit 0" };
            assert_eq!(said(&set.run(set.inside(fine, &linked)).await).0, Some(0.0));
            // Windows may hold the folder a moment after the command that ran in it
            for tries in 0.. {
                match std::fs::remove_dir(&linked) {
                    Ok(()) => break,
                    Err(error) => assert!(tries < 250, "{error}"),
                }
                sleep(Duration::from_millis(20)).await;
            }
            link(&outside, &linked);
            assert!(matches!(set.refused(set.inside(marker, &linked)).await, ScriptRefused::Folder(_)));
            assert!(!outside.join("marker").exists());
        })
        .await;
    }

    /// starts nothing when a key is missing, and names it
    #[tokio::test]
    async fn starts_nothing_when_a_key_is_missing() {
        local(async {
            let with_nul = format!("{TOKEN}\0");
            for saved in [&[][..], &[("TOKEN", "")], &[("TOKEN", with_nul.as_str())]] {
                let set = set_up_with(saved);
                let refused = set.refused(set.with_keys("echo ran > marker-key", &["TOKEN"])).await;
                assert_eq!(refused, ScriptRefused::Key("TOKEN".to_owned()));
                assert_eq!(refused.to_string(), "The script needs the key TOKEN, and there is none to give it.");
                sleep(Duration::from_millis(100)).await;
                assert!(!set.work.join("marker-key").exists());
            }
        })
        .await;
    }

    /// starts nothing when a key chosen for it cannot be given, and says why
    #[tokio::test]
    async fn starts_nothing_when_a_linked_key_cannot_be_given() {
        local(async {
            let set = set_up_with(&[("TOKEN", TOKEN)]);
            set.host.refusal.replace(Some("Not started: the saved key TOKEN is gone.".to_owned()));
            let refused = set.refused(set.with_keys("echo ran > marker-linked", &["TOKEN"])).await;
            assert_eq!(refused.to_string(), "Not started: the saved key TOKEN is gone.");
            sleep(Duration::from_millis(100)).await;
            assert!(!set.work.join("marker-linked").exists());
        })
        .await;
    }

    /// gives the keys it asks for, and those only, in the environment
    #[tokio::test]
    async fn gives_the_keys_it_asks_for_and_those_only() {
        local(async {
            let set = set_up();
            let command = set.node("keys", "process.stdout.write(process.env.TOKEN?.length + \" \" + process.env.OTHER)");
            let owner = ScriptOwner::Trigger("t1".to_owned());
            let result = set.run(ScriptRequest { owner: owner.clone(), ..set.with_keys(&command, &["TOKEN"]) }).await;
            assert_eq!(result.stdout, format!("{} undefined", TOKEN.len()));
            assert_eq!(*set.host.asked.borrow(), [(owner, vec!["TOKEN".to_owned()], set.work.clone())]);
        })
        .await;
    }

    /// masks a key the script writes, in both streams and however it is written
    #[tokio::test]
    async fn masks_a_key_the_script_writes() {
        local(async {
            let set = set_up();
            let code = "const key = process.env.TOKEN; process.stdout.write([\"out\", key, Buffer.from(key).toString(\"base64url\")].join(\" \") + \"\\n\"); setTimeout(() => process.stderr.write(\"err \" + key), 100);";
            let result = set.run(set.with_keys(&set.node("echo", code), &["TOKEN"])).await;
            assert_eq!(result.stdout, format!("out {MASK} {MASK}"));
            assert_eq!(result.outcome.output, format!("out {MASK} {MASK}\nerr {MASK}"));
        })
        .await;
    }

    /// takes the colours out before it looks for keys
    #[tokio::test]
    async fn takes_the_colours_out_before_it_looks_for_keys() {
        local(async {
            let set = set_up();
            let code = "const key = process.env.TOKEN; process.stdout.write(\"\\u001b[32m\" + key.slice(0, 9) + \"\\u001b[1m\" + key.slice(9) + \"\\u001b[0m done\");";
            let result = set.run(set.with_keys(&set.node("colour", code), &["TOKEN"])).await;
            assert_eq!(result.outcome.output, format!("{MASK} done"));
        })
        .await;
    }

    #[test]
    fn takes_out_what_node_takes_out() {
        // each right side is what node 24 wrote for stripVTControlCharacters(left)
        for (text, said) in [
            ("\u{1b}[32mgreen\u{1b}[0m", "green"),
            ("\u{1b}]0;title\u{7}x", "x"),
            ("\u{1b}]8;;http://a.b/c?d=1\u{1b}\\link\u{1b}]8;;\u{1b}\\", "link"),
            ("\u{1b}(Bx \u{1b}[?25lx \u{9b}31mx", "x x x"),
            ("\u{1b}x a\u{1b}", "\u{1b}x a\u{1b}"),
            ("\u{1b}]0;a b\u{7}y", ";a b\u{7}y"),
            ("\u{1b}[38:5:1mz", ":5:1mz"),
            ("\u{1b}]0;never ends", "ever ends"),
            ("\u{1b}[12345mX \u{1b}[١mX", "mX \u{1b}[١mX"),
        ] {
            assert_eq!(without_controls(text), said, "{text:?}");
        }
    }

    /// keeps the last characters of a long output
    #[tokio::test]
    async fn keeps_the_last_characters_of_a_long_output() {
        local(async {
            let set = set_up();
            let result = set.run(set.request(&set.node("long", "process.stdout.write('x'.repeat(100000) + 'end')"))).await;
            assert_eq!(text::len(&result.outcome.output), MAX_SCRIPT_OUTPUT);
            assert_eq!(text::len(&result.stdout), MAX_SCRIPT_OUTPUT);
            assert!(result.outcome.output.ends_with("xend"));
        })
        .await;
    }

    /// leaves nothing of a key cut in two by the limit on what is kept
    #[tokio::test]
    async fn leaves_nothing_of_a_key_cut_in_two() {
        local(async {
            let set = set_up();
            // only keys: once masked, what is kept is shorter than the last characters asked for, the cut start included
            // the odd character puts the limit in the middle of a key
            let command = set.node("flood", "process.stdout.write(process.env.TOKEN.repeat(2000) + '!')");
            let result = set.run(set.with_keys(&command, &["TOKEN"])).await;
            for said in [&result.outcome.output, &result.stdout] {
                let dots = said.strip_suffix('!').expect("ends with the odd character");
                assert!(!dots.is_empty() && dots.chars().all(|c| c == '•'), "{said}");
            }
        })
        .await;
    }

    /// stops every running script, and starts none after
    #[tokio::test]
    async fn stops_every_running_script() {
        local(async {
            let set = set_up();
            let wait = set.node("wait", "setTimeout(() => {}, 30000)");
            let (_sender, receiver) = watch::channel(false);
            let running = [set.scripts.run(set.request(&wait)), set.scripts.run(ScriptRequest { stop: Some(receiver), ..set.request(&wait) })];
            sleep(Duration::from_millis(300)).await;
            set.scripts.stop_all().await;
            // they have ended: nothing is left to wait for
            for each in running {
                assert!(each.now_or_never().expect("ended").expect("a result").outcome.stopped);
            }
            assert!(set.run(set.request("echo ran > marker-late")).await.outcome.stopped);
            sleep(Duration::from_millis(200)).await;
            assert!(!set.work.join("marker-late").exists());
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stops_a_script_nobody_waits_for_before_it_says_all_ended() {
        local(async {
            let set = set_up();
            drop(set.scripts.run(set.request("sleep 30 & echo $! > pid; wait")));
            sleep(Duration::from_millis(300)).await;
            set.scripts.stop_all().await;
            let pid = std::fs::read_to_string(set.work.join("pid")).expect("it started");
            assert!(!alive_after_a_while(pid.trim().parse().unwrap()).await);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn tells_a_script_killed_by_a_signal_from_one_that_did_not_start() {
        local(async {
            let set = set_up();
            let killed = set.run(set.request("kill -9 $$")).await;
            assert_eq!((said(&killed), killed.outcome.output.as_str()), ((None, false, false), ""));
            let shell = Shell::new(Environment::from([("SHELL".to_owned(), "/nowhere/sh".to_owned())]));
            let scripts = Scripts::new(Rc::new(shell), set.host.clone());
            let never = scripts.run(set.request("true")).await.expect("not refused");
            assert_eq!(said(&never), (None, false, false));
            assert!(never.outcome.output.contains("/nowhere/sh"), "{}", never.outcome.output);
        })
        .await;
    }
}
