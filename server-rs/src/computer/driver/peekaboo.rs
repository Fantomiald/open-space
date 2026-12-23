//! Peekaboo as an MCP server: one JSON message a line on its stdio.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, spawn_local};

use crate::base::environment::Environment;
use crate::base::json::{Json, Value, as_array, as_json, as_string, parse, stringify};
use crate::base::lines::{Lines, Utf8Pieces};
use crate::base::process_tree::{self, Signal, Tree};
use crate::base::text;

use super::*;

pub(super) fn home_in(folder: &Path) -> PathBuf {
    folder.join("home")
}

fn pictures_in(folder: &Path) -> PathBuf {
    folder.join("pictures")
}

fn captures_in(home: &Path) -> PathBuf {
    home.join(".peekaboo").join("snapshots")
}

/// `rm -rf`, of a file, a folder or a link (never what it points to).
fn remove(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir()) {
        let _ = std::fs::remove_dir_all(path);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

struct Pending {
    reply: oneshot::Sender<Result<Value, DriverError>>,
    /// ends the driver when no answer comes, whether or not anyone still waits for it
    timer: JoinHandle<()>,
}

/// What the driver's handle and the tasks that read its program both hold.
struct Shared {
    alive: Cell<bool>,
    tree: Tree,
    /// the lines to write, in order, so that two calls never mix
    input: mpsc::UnboundedSender<String>,
    pending: RefCell<HashMap<u64, Pending>>,
    last_id: Cell<u64>,
    /// of the last look
    snapshot: RefCell<String>,
    /// the end of what it wrote on its standard error, to say why it stopped
    said: RefCell<String>,
    pictures: PathBuf,
    own_home: PathBuf,
    account_home: PathBuf,
    timeout: Duration,
}

impl Shared {
    fn stop(&self, reason: DriverReason, message: &str) {
        if !self.alive.replace(false) {
            return;
        }
        self.tree.signal(Signal::Kill);
        for (_, waiting) in self.pending.take() {
            waiting.timer.abort();
            let _ = waiting.reply.send(Err(DriverError::new(reason, message)));
        }
        let snapshot = self.snapshot.borrow().clone();
        self.forget(&snapshot, &[]);
        remove(&captures_in(&self.own_home));
    }

    /// Removes a capture, or only `files` of it, by its name: the account's home may hold the user's own.
    fn forget(&self, snapshot: &str, files: &[&str]) {
        // a name, never a path
        if snapshot.is_empty() || !snapshot.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
            return;
        }
        for home in [&self.own_home, &self.account_home] {
            let capture = captures_in(home).join(snapshot);
            if files.is_empty() {
                remove(&capture);
            }
            for file in files {
                remove(&capture.join(file));
            }
        }
    }

    fn receive(&self, line: &str) {
        let Some(Value::Object(mut message)) = parse(line) else { return };
        // a request of its own may bear the number of one of ours
        if message.contains_key("method") {
            return;
        }
        let Some(waiting) = message.get("id").and_then(Value::as_u64).and_then(|id| self.pending.borrow_mut().remove(&id)) else { return };
        waiting.timer.abort();
        let answer = match message.get("error") {
            Some(Value::Object(error)) => Err(DriverError::new(DriverReason::Refused, as_string(error.get("message").unwrap_or(&Value::Null), ""))),
            _ => Ok(message.remove("result").unwrap_or_default()),
        };
        let _ = waiting.reply.send(answer);
    }

    fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        // a program that just ended: the close says it
        let _ = self.input.send(format!("{}\n", stringify(&message)));
    }

    async fn request(self: &Rc<Self>, method: &str, params: Value) -> Result<Value, DriverError> {
        if !self.alive.get() {
            return Err(DriverError::new(DriverReason::Stopped, "The driver is not running."));
        }
        let id = self.last_id.get() + 1;
        self.last_id.set(id);
        let (reply, answer) = oneshot::channel();
        let shared = self.clone();
        // one that does not answer is ended: what it was asked must not happen later
        let timer = spawn_local(async move {
            tokio::time::sleep(shared.timeout).await;
            shared.stop(DriverReason::Timeout, &format!("The driver did not answer in {} s.", text::number(shared.timeout.as_secs_f64())));
        });
        self.pending.borrow_mut().insert(id, Pending { reply, timer });
        self.send(json!({ "id": id, "method": method, "params": params }));
        answer.await.unwrap_or_else(|_| Err(DriverError::new(DriverReason::Stopped, "The driver stopped.")))
    }

    async fn tool(self: &Rc<Self>, name: &str, arguments: Value) -> Result<Answer, DriverError> {
        Ok(answer_of(&self.request("tools/call", json!({ "name": name, "arguments": arguments })).await?))
    }

    /// A call that must succeed.
    async fn sure(self: &Rc<Self>, name: &str, arguments: Value) -> Result<Answer, DriverError> {
        let answer = self.tool(name, arguments).await?;
        if answer.is_error {
            return Err(DriverError::new(DriverReason::Refused, answer.said));
        }
        Ok(answer)
    }
}

async fn write(mut to: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = lines.recv().await {
        if to.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn read(shared: Rc<Shared>, from: ChildStdout) {
    let mut lines = Lines::new(BufReader::new(from));
    while let Ok(Some(line)) = lines.next().await {
        shared.receive(&line);
    }
}

async fn listen(shared: Rc<Shared>, mut from: ChildStderr) {
    let mut piece = [0; 4096];
    let mut pieces = Utf8Pieces::default();
    while let Ok(read @ 1..) = from.read(&mut piece).await {
        let mut said = shared.said.borrow_mut();
        said.push_str(&pieces.push(&piece[..read]));
        *said = text::slice(&said, -500, None);
    }
}

/// Until the program is gone and all it said was read.
async fn follow(shared: Rc<Shared>, mut child: Child, output: ChildStdout, errors: ChildStderr) {
    let reading = spawn_local(read(shared.clone(), output));
    let listening = spawn_local(listen(shared.clone(), errors));
    let _ = child.wait().await;
    // what it started holds its output open
    shared.tree.signal(Signal::Kill);
    let _ = reading.await;
    let _ = listening.await;
    let why = format!("The driver stopped. {}", text::trim(&shared.said.borrow()));
    shared.stop(DriverReason::Stopped, text::trim(&why));
}

/// `cut`: the element list stopped short, which only the text says
struct Answer {
    said: String,
    meta: Json,
    image: Option<(String, String)>,
    is_error: bool,
    cut: bool,
}

fn answer_of(result: &Value) -> Answer {
    let result = as_json(result);
    let field = |name: &str| result.get(name).unwrap_or(&Value::Null);
    let blocks: Vec<&Json> = as_array(field("content")).iter().filter_map(Value::as_object).collect();
    let word = |block: &Json, name: &str| as_string(block.get(name).unwrap_or(&Value::Null), "").to_owned();
    let image = blocks.iter().find(|block| word(block, "type") == "image").map(|block| (word(block, "data"), word(block, "mimeType")));
    let all = blocks.iter().map(|block| word(block, "text")).collect::<Vec<_>>().join(" ");
    let all = text::trim(&all);
    let said = text::slice(all, 0, Some(500));
    Answer {
        said: if said.is_empty() { "The driver said no more.".to_owned() } else { said },
        cut: all.split(['\n', '\r', '\u{2028}', '\u{2029}']).any(|line| line.starts_with("Warning: AX tree truncated") || line.starts_with("Warning: AX tree incomplete")),
        meta: as_json(field("_meta")).clone(),
        image,
        is_error: field("isError") == &Value::Bool(true),
    }
}

impl Answer {
    fn done(&self) -> Done {
        Done { confirmed: !self.is_error && self.meta.get("state") != Some(&json!("dispatched_unverified")) }
    }
}

fn number_in(value: &Value, name: &str) -> Option<f64> {
    value[name].as_f64().filter(|number| number.is_finite())
}

fn bounds_of(value: &Value) -> Option<Bounds> {
    Some(Bounds { x: number_in(value, "x")?, y: number_in(value, "y")?, width: number_in(value, "width")?, height: number_in(value, "height")? })
}

fn element_of(row: &Value) -> DriverElement {
    let word = |name: &str| row[name].as_str().map(str::to_owned);
    DriverElement {
        screen: ScreenElement { ax_role: word("ax_role"), role_description: word("role_description") },
        id: word("id").unwrap_or_default(),
        role: word("role").unwrap_or_default(),
        label: word("label"),
        title: word("title"),
        value: word("value"),
        bounds: bounds_of(&row["bounds"]),
    }
}

/// The picture's file, gone once it is read, even by a look nobody waits for any more.
struct Picture(PathBuf);

impl Drop for Picture {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// The capture a click uses up, gone however the click ends.
struct Used<'a>(&'a Shared, &'a str);

impl Drop for Used<'_> {
    fn drop(&mut self) {
        self.0.forget(self.1, &[]);
    }
}

async fn see(shared: Rc<Shared>, window_id: i64) -> Result<Look, DriverError> {
    let mut name = [0; 16];
    let _ = SystemRandom::new().fill(&mut name);
    let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
    let file = Picture(shared.pictures.join(format!("{name}.png")));
    // the path, or the program leaves its picture among the temporary files
    // fresh, or the elements may be those of a moment ago; larger limits than its own, which cut most apps short
    // ponytail: a list still cut only withholds the picture
    let arguments =
        json!({ "window_id": window_id, "include_elements": true, "fresh": true, "max_depth": 40, "max_elements": 3000, "max_children": 500, "path": file.0.to_string_lossy() });
    let Answer { mut meta, image, said, cut, .. } = shared.sure("see", arguments).await?;
    let context = meta.remove("coordinate_context").unwrap_or_default();
    let size = &context["delivered_image_size"];
    let size = number_in(size, "width").zip(number_in(size, "height")).map(|(width, height)| Size { width, height });
    let snapshot = as_string(meta.get("snapshot_id").unwrap_or(&Value::Null), "").to_owned();
    shared.forget(&shared.snapshot.replace(snapshot.clone()), &[]);
    shared.forget(&snapshot, &["raw.png", "annotated.png"]);
    let picture = image.and_then(|(data, kind)| Some((STANDARD.decode(data).ok()?, kind)));
    match (picture, bounds_of(&context["logical_bounds"]), size) {
        (Some((picture, kind)), Some(bounds), Some(size)) if !snapshot.is_empty() => Ok(Look {
            picture,
            kind,
            size,
            bounds,
            snapshot,
            elements: meta.get("ui_elements").and_then(Value::as_array).filter(|_| !cut).map(|rows| rows.iter().filter(|row| row.is_object()).map(element_of).collect()),
        }),
        _ => Err(DriverError::new(DriverReason::Refused, format!("The driver gave no usable picture. {said}"))),
    }
}

struct Peekaboo {
    shared: Rc<Shared>,
    env: Environment,
}

impl Drop for Peekaboo {
    fn drop(&mut self) {
        self.kill();
    }
}

impl Peekaboo {
    /// Typing and scrolling in front: Peekaboo has no accept_dispatched for them, and answers an error when the input
    /// went but it cannot tell what it did.
    async fn dispatched(&self, name: &str, arguments: Value) -> Result<Done, DriverError> {
        let answer = self.shared.tool(name, arguments).await?;
        let went = answer.meta.get("mutation_dispatched") == Some(&Value::Bool(true));
        let unsure = matches!(answer.meta.get("state").and_then(Value::as_str), Some("dispatched_unverified" | "indeterminate"));
        if answer.is_error && !(went && unsure) {
            return Err(DriverError::new(DriverReason::Refused, answer.said));
        }
        Ok(answer.done())
    }
}

impl Driver for Peekaboo {
    fn alive(&self) -> bool {
        self.shared.alive.get()
    }

    fn permissions(&self) -> LocalBoxFuture<'_, Result<Permissions, DriverError>> {
        Box::pin(async {
            // an error when one is missing, with the same data
            let Answer { meta, said, .. } = self.shared.tool("permissions", json!({})).await?;
            let Some(screen) = meta.get("screen_recording").and_then(Value::as_bool) else { return Err(DriverError::new(DriverReason::Refused, said)) };
            let given = |name: &str| meta.get(name) == Some(&Value::Bool(true));
            Ok(Permissions { screen, accessibility: given("accessibility") && given("event_synthesizing") })
        })
    }

    fn look(&self, window_id: i64) -> LocalBoxFuture<'_, Result<Look, DriverError>> {
        // a task of its own: what it wrote of the screen is removed even when nobody waits for it any more
        let looking = spawn_local(see(self.shared.clone(), window_id));
        Box::pin(async { looking.await.unwrap_or_else(|_| Err(DriverError::new(DriverReason::Stopped, "The driver stopped."))) })
    }

    fn click(&self, click: Click) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        Box::pin(async move {
            let Click { snapshot, x, y, button, double } = click;
            let mut arguments = json!({
                "coords": format!("{},{}", text::number(x), text::number(y)),
                "coordinate_space": "image_pixels",
                "coordinate_reference": snapshot,
                "snapshot": snapshot,
                "foreground": true,
                "accept_dispatched": true,
            });
            match button {
                Button::Left => {}
                Button::Right => arguments["right"] = json!(true),
                Button::Middle => arguments["middle"] = json!(true),
            }
            if double {
                arguments["double"] = json!(true);
            }
            let _used = Used(&self.shared, &snapshot);
            Ok(self.shared.sure("click", arguments).await?.done())
        })
    }

    fn type_text(&self, window_id: i64, text: String) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        Box::pin(async move { self.dispatched("type", json!({ "text": text, "window_id": window_id, "foreground": true })).await })
    }

    fn press(&self, window_id: i64, keys: Vec<String>) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        Box::pin(async move { Ok(self.shared.sure("press", json!({ "keys": keys, "window_id": window_id, "foreground": true, "accept_dispatched": true })).await?.done()) })
    }

    fn scroll(&self, scroll: Scroll) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        Box::pin(async move {
            let Scroll { x, y, direction, amount } = scroll;
            // a scroll in front goes where the pointer is; rounded as Math.round does
            self.shared.sure("move", json!({ "to": format!("{},{}", text::number((x + 0.5).floor()), text::number((y + 0.5).floor())), "foreground": true })).await?;
            let direction = match direction {
                Direction::Up => "up",
                Direction::Down => "down",
                Direction::Left => "left",
                Direction::Right => "right",
            };
            self.dispatched("scroll", json!({ "direction": direction, "amount": amount, "foreground": true })).await
        })
    }

    fn open<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Result<(), DriverError>> {
        Box::pin(async move { perform(open_command(&self.env, &["-b", bundle_id]), bare_environment(&self.env), "The app could not be opened.").await })
    }

    fn kill(&self) {
        self.shared.stop(DriverReason::Stopped, "The driver was stopped.");
    }
}

/// Checks the program, starts it and waits until it answers. The caller ends it with kill().
pub async fn start_driver(folder: &Path, options: &DriverOptions) -> Result<Rc<dyn Driver>, DriverError> {
    let (program, args) = program_command(folder, &["mcp", "serve", "--allow-foreground"], options).await?;
    let not_started = |error: std::io::Error| DriverError::new(DriverReason::Stopped, format!("The driver could not start. {error}"));
    // what an earlier run left of the screen; then folders for the user only
    for each in [captures_in(&home_in(folder)), pictures_in(folder)] {
        remove(&each);
    }
    for each in [home_in(folder), pictures_in(folder)] {
        let mut own = std::fs::DirBuilder::new();
        own.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut own, 0o700);
        own.create(each).map_err(not_started)?;
    }
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(driver_environment(folder, &options.env)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // in a group of its own: one signal ends it and all it started
    let (mut child, tree) = process_tree::spawn(command).map_err(not_started)?;
    let (input, lines) = mpsc::unbounded_channel();
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err(not_started(std::io::Error::other("no stdio")));
    };
    let shared = Rc::new(Shared {
        alive: Cell::new(true),
        tree,
        input,
        pending: RefCell::default(),
        last_id: Cell::new(0),
        snapshot: RefCell::default(),
        said: RefCell::default(),
        pictures: pictures_in(folder),
        own_home: home_in(folder),
        account_home: options.home.clone(),
        timeout: options.timeout,
    });
    spawn_local(write(stdin, lines));
    spawn_local(follow(shared.clone(), child, stdout, stderr));
    // dropped, and so ended, if it does not answer or nobody waits for it any more
    let driver = Peekaboo { shared, env: options.env.clone() };
    driver.shared.request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "atrium", "version": "1" } })).await?;
    driver.shared.send(json!({ "method": "notifications/initialized" }));
    Ok(Rc::new(driver))
}
