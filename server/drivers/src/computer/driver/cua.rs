//! Cua Driver as an MCP server: one JSON message a line on its stdio.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, spawn_local};

use futures_util::future::LocalBoxFuture;

use crate::base::environment::Environment;
use crate::base::json::{Json, Value, as_array, as_json, as_string, parse, stringify};
use crate::base::lines::{Lines, Utf8Pieces};
use crate::base::process_tree::{self, Signal, Tree};
use crate::base::text;

use super::*;

const MAX_ELEMENTS: u32 = 3000;
const ACTIONS: [&str; 4] = ["AXPress", "AXConfirm", "AXPick", "AXIncrement"];

fn home_in(folder: &Path) -> std::path::PathBuf {
    folder.join("driver-home")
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
    /// the end of what it wrote on its standard error, to say why it stopped
    said: RefCell<String>,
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

    /// A call of a tool; `accepted`: an error of this code is an answer all the same.
    async fn tool(self: &Rc<Self>, name: &str, arguments: Value, accepted: Option<&str>) -> Result<Answer, DriverError> {
        let answer = answer_of(&self.request("tools/call", json!({ "name": name, "arguments": arguments })).await?);
        if answer.is_error && !accepted.is_some_and(|code| answer.data.get("code").is_some_and(|found| found == code)) {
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

struct Answer {
    said: String,
    data: Json,
    image: Option<(String, String)>,
    is_error: bool,
}

fn answer_of(result: &Value) -> Answer {
    let result = as_json(result);
    let field = |name: &str| result.get(name).unwrap_or(&Value::Null);
    let blocks: Vec<&Json> = as_array(field("content")).iter().filter_map(Value::as_object).collect();
    let word = |block: &Json, name: &str| as_string(block.get(name).unwrap_or(&Value::Null), "").to_owned();
    let image = blocks.iter().find(|block| word(block, "type") == "image").map(|block| (word(block, "data"), word(block, "mimeType")));
    let all = blocks.iter().map(|block| word(block, "text")).collect::<Vec<_>>().join(" ");
    let said = text::slice(text::trim(&all), 0, Some(500));
    Answer {
        said: if said.is_empty() { "The driver said no more.".to_owned() } else { said },
        data: as_json(field("structuredContent")).clone(),
        image,
        is_error: field("isError") == &Value::Bool(true),
    }
}

fn number_in(value: &Value, name: &str) -> Option<f64> {
    value[name].as_f64().filter(|number| number.is_finite())
}

fn bounds_of(value: &Value) -> Option<Bounds> {
    Some(Bounds { x: number_in(value, "x")?, y: number_in(value, "y")?, width: number_in(value, "width")?, height: number_in(value, "height")? })
}

fn element_of(row: &Value) -> DriverElement {
    let word = |name: &str| row[name].as_str().unwrap_or_default().to_owned();
    let frame = &row["screenshot_frame"];
    let at = number_in(frame, "x").zip(number_in(frame, "y")).zip(number_in(frame, "w").zip(number_in(frame, "h")));
    DriverElement {
        screen: ScreenElement { role: word("role"), subrole: word("subrole") },
        id: word("element_token"),
        label: ["label", "title", "placeholder"].into_iter().map(word).find(|said| !said.is_empty()).unwrap_or_default(),
        value: word("value"),
        url: word("url"),
        actionable: row["enabled"] != false
            && row["actions"].as_array().is_some_and(|actions| actions.iter().any(|action| action.as_str().is_some_and(|action| ACTIONS.contains(&action)))),
        at: at.map(|((x, y), (width, height))| Point { x: x + width / 2.0, y: y + height / 2.0 }),
    }
}

fn elements_of(data: &Json) -> Option<Vec<DriverElement>> {
    let rows = data.get("elements").and_then(Value::as_array)?;
    (data.get("truncated") == Some(&Value::Bool(false))).then(|| rows.iter().filter(|row| row.is_object()).map(element_of).collect())
}

/// `first` with what `more` adds.
fn with(mut first: Value, more: Value) -> Value {
    if let (Value::Object(first), Value::Object(more)) = (&mut first, more) {
        first.extend(more);
    }
    first
}

struct Cua {
    shared: Rc<Shared>,
    env: Environment,
}

impl Drop for Cua {
    fn drop(&mut self) {
        self.kill();
    }
}

impl Cua {
    /// An input to one window, sent without bringing it to the front.
    async fn act(&self, name: &str, target: Target, arguments: Value, accepted: Option<&str>) -> Result<Done, DriverError> {
        let base = json!({ "session": "agent", "pid": target.pid, "window_id": target.window_id, "delivery_mode": "background" });
        Ok(done_of(&self.shared.tool(name, with(base, arguments), accepted).await?))
    }

    async fn window_state(&self, target: Target, looker: Looker, picture: bool) -> Result<Answer, DriverError> {
        let session = match looker {
            Looker::Agent => "agent",
            Looker::Viewers => "viewers",
        };
        let arguments =
            json!({ "session": session, "pid": target.pid, "window_id": target.window_id, "tree_format": "elements", "max_elements": MAX_ELEMENTS, "include_screenshot": picture });
        self.shared.tool("get_window_state", arguments, None).await
    }

    async fn on_mac(&self, script: MacScript, argument: &str, failure: &str) -> Result<String, DriverError> {
        perform(mac_command(&self.env, script, argument), bare_environment(&self.env), failure).await
    }

    async fn agent_screens(&self) -> Result<Vec<Value>, DriverError> {
        let answer = self.shared.tool("agent_display", json!({ "session": "agent", "action": "list" }), None).await?;
        Ok(answer.data.get("displays").and_then(Value::as_array).map(|displays| displays.iter().filter(|each| each.is_object()).cloned().collect()).unwrap_or_default())
    }
}

fn done_of(answer: &Answer) -> Done {
    Done { confirmed: answer.data.get("effect").is_some_and(|effect| effect == "confirmed") }
}

type Said<'a, T> = LocalBoxFuture<'a, Result<T, DriverError>>;

impl Driver for Cua {
    fn alive(&self) -> bool {
        self.shared.alive.get()
    }

    fn permissions(&self) -> Said<'_, Permissions> {
        Box::pin(async {
            let Answer { data, said, .. } = self.shared.tool("check_permissions", json!({}), None).await?;
            let Some(screen) = data.get("screen_recording").and_then(Value::as_bool) else { return Err(DriverError::new(DriverReason::Refused, said)) };
            Ok(Permissions { screen, accessibility: data.get("accessibility") == Some(&Value::Bool(true)) })
        })
    }

    fn look(&self, target: Target, looker: Looker) -> Said<'_, Look> {
        Box::pin(async move {
            let Answer { data, image, said, .. } = self.window_state(target, looker, true).await?;
            let number = |name: &str| data.get(name).and_then(Value::as_f64).filter(|number| number.is_finite());
            let size = number("screenshot_width").zip(number("screenshot_height")).map(|(width, height)| Size { width, height });
            let snapshot = as_string(data.get("capture_id").unwrap_or(&Value::Null), "").to_owned();
            let picture = image.and_then(|(picture, kind)| Some((STANDARD.decode(picture).ok()?, kind)));
            match (picture, size) {
                (Some((picture, kind)), Some(size)) if !snapshot.is_empty() => Ok(Look { picture, kind, size, snapshot, elements: elements_of(&data) }),
                _ => Err(DriverError::new(DriverReason::Refused, format!("The driver gave no usable picture. {said}"))),
            }
        })
    }

    fn elements(&self, target: Target) -> Said<'_, Option<Vec<DriverElement>>> {
        Box::pin(async move { Ok(elements_of(&self.window_state(target, Looker::Viewers, false).await?.data)) })
    }

    fn click(&self, target: Target, click: Click) -> Said<'_, Done> {
        Box::pin(async move {
            let Click { spot, button, double } = click;
            let (name, arguments) = match spot {
                Spot::Element(element) if double => ("double_click", json!({ "element_token": element })),
                Spot::Element(element) => ("click", json!({ "element_token": element, "button": button.word() })),
                Spot::Point { x, y, .. } if double => ("double_click", json!({ "x": x, "y": y })),
                Spot::Point { x, y, .. } if button == Button::Right => ("right_click", json!({ "x": x, "y": y })),
                Spot::Point { snapshot, x, y } => ("click", json!({ "x": x, "y": y, "button": button.word(), "capture_id": snapshot })),
            };
            self.act(name, target, arguments, None).await
        })
    }

    fn set_value(&self, target: Target, element: String, value: String) -> Said<'_, Done> {
        Box::pin(async move {
            let arguments = json!({ "session": "agent", "pid": target.pid, "window_id": target.window_id, "element_token": element, "value": value });
            Ok(done_of(&self.shared.tool("set_value", arguments, None).await?))
        })
    }

    fn type_text(&self, target: Target, text: String) -> Said<'_, Done> {
        Box::pin(async move { self.act("type_text", target, json!({ "text": text }), None).await })
    }

    fn press(&self, target: Target, chord: String) -> Said<'_, Done> {
        Box::pin(async move {
            let keys = driver_keys(&chord);
            match keys.as_slice() {
                [key] => self.act("press_key", target, json!({ "key": key }), None).await,
                _ => self.act("hotkey", target, json!({ "keys": keys }), None).await,
            }
        })
    }

    fn scroll(&self, target: Target, scroll: Scroll) -> Said<'_, Done> {
        Box::pin(async move {
            let Scroll { x, y, direction, amount } = scroll;
            // Electron's windows often scroll although the driver could not see it: the next picture tells
            self.act("scroll", target, json!({ "x": x, "y": y, "direction": direction.word(), "amount": amount }), Some("background_unavailable")).await
        })
    }

    fn open<'a>(&'a self, bundle_id: &'a str) -> Said<'a, i64> {
        Box::pin(async move {
            let running = self.on_mac(MacScript::Start, bundle_id, "The app could not be started.").await?.parse().unwrap_or(0);
            // launch_app asks a running app for its window again, and some then put themselves in front
            if running > 0 && self.main_window(running).await?.is_some() {
                return Ok(running);
            }
            let Answer { data, said, .. } = self.shared.tool("launch_app", json!({ "session": "agent", "bundle_id": bundle_id }), None).await?;
            data.get("pid").and_then(Value::as_i64).ok_or_else(|| DriverError::new(DriverReason::Refused, said))
        })
    }

    fn main_window(&self, pid: i64) -> Said<'_, Option<Target>> {
        Box::pin(async move {
            let area = |window: &AppWindow| window.bounds.width * window.bounds.height;
            let windows = self.windows(pid).await?;
            let shown = windows.iter().filter(|each| each.layer == 0 && !each.title.is_empty() && area(each) > 1.0);
            // the first of the largest ones
            let largest = shown.reduce(|largest, each| if area(each) > area(largest) { each } else { largest });
            Ok(largest.map(|window| Target { pid, window_id: window.id }))
        })
    }

    fn windows(&self, pid: i64) -> Said<'_, Vec<AppWindow>> {
        Box::pin(async move {
            let answer = self.shared.tool("list_windows", json!({ "pid": pid }), None).await?;
            let rows = answer.data.get("windows").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            Ok(rows
                .iter()
                .filter_map(|each| {
                    let title = each["title"].as_str().unwrap_or_default().to_owned();
                    Some(AppWindow { id: each["window_id"].as_i64()?, title, layer: each["layer"].as_i64()?, bounds: bounds_of(&each["bounds"])? })
                })
                .collect())
        })
    }

    fn set_frame(&self, target: Target, bounds: Bounds) -> Said<'_, ()> {
        Box::pin(async move {
            let Bounds { x, y, width, height } = bounds;
            let arguments = json!({ "session": "agent", "pid": target.pid, "window_id": target.window_id, "x": x, "y": y, "width": width, "height": height });
            self.shared.tool("set_window_frame", arguments, None).await.map(drop)
        })
    }

    fn show(&self, pid: i64) -> Said<'_, ()> {
        Box::pin(async move { self.on_mac(MacScript::Show, &pid.to_string(), "The app could not be shown.").await.map(drop) })
    }

    fn agent_screen(&self) -> Said<'_, Option<Bounds>> {
        Box::pin(async { Ok(self.agent_screens().await?.first().and_then(bounds_of)) })
    }

    fn add_agent_screen(&self, size: Size) -> Said<'_, Bounds> {
        Box::pin(async move {
            let arguments = json!({ "session": "agent", "action": "create", "name": "Snowkite", "width": size.width, "height": size.height });
            let Answer { data, said, .. } = self.shared.tool("agent_display", arguments, None).await?;
            let display = data.get("display_id").map(ToString::to_string).unwrap_or_default();
            // one that cannot be put aside is used where macOS put it
            let _ = self.on_mac(MacScript::Corner, &display, "The screen could not be put aside.").await;
            self.agent_screen().await?.ok_or_else(|| DriverError::new(DriverReason::Refused, said))
        })
    }

    fn remove_agent_screen(&self) -> Said<'_, ()> {
        Box::pin(async {
            for display in self.agent_screens().await? {
                self.shared.tool("agent_display", json!({ "session": "agent", "action": "remove", "display_id": display["display_id"] }), None).await?;
            }
            Ok(())
        })
    }

    fn kill(&self) {
        self.shared.stop(DriverReason::Stopped, "The driver was stopped.");
    }
}

/// The command that runs the installed program, once it was checked.
async fn program_command(folder: &Path, args: &[&str], options: &DriverOptions) -> Result<(String, Vec<String>), DriverError> {
    if let Some(other) = replacement(&options.env, args) {
        return Ok(other);
    }
    install::fit(folder, options.release.as_ref()).await?;
    Ok((install::program_in(folder).to_string_lossy().into_owned(), owned(args)))
}

/// Its own home, and nothing it would send or fetch by itself.
fn driver_environment(folder: &Path, env: &Environment) -> Environment {
    let home = home_in(folder).to_string_lossy().into_owned();
    let mut driver = bare_environment(env);
    for (name, value) in [
        // where Foundation puts the home folder, and so whatever it writes
        ("HOME", home.as_str()),
        ("CFFIXED_USER_HOME", home.as_str()),
        ("CUA_DRIVER_EMBEDDED", "1"),
        ("CUA_DRIVER_RS_TELEMETRY_ENABLED", "false"),
        ("CUA_TELEMETRY_ENABLED", "false"),
        ("CUA_DRIVER_RS_UPDATE_CHECK", "false"),
    ] {
        driver.insert(name.to_owned(), value.to_owned());
    }
    driver
}

/// Checks the program, starts it and waits until it answers. The caller ends it with kill().
pub async fn start_driver(folder: &Path, options: &DriverOptions) -> Result<Rc<dyn Driver>, DriverError> {
    let (program, args) = program_command(folder, &["mcp", "--embedded", "--direct"], options).await?;
    let not_started = |error: std::io::Error| DriverError::new(DriverReason::Stopped, format!("The driver could not start. {error}"));
    // nothing of an earlier run; then a folder for the user only
    let home = home_in(folder);
    let _ = std::fs::remove_dir_all(&home);
    let mut own = std::fs::DirBuilder::new();
    own.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut own, 0o700);
    own.create(&home).map_err(not_started)?;
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(driver_environment(folder, &options.env)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // in a group of its own: one signal ends it and all it started
    let (mut child, tree) = process_tree::spawn(command).map_err(not_started)?;
    let (input, lines) = mpsc::unbounded_channel();
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err(not_started(std::io::Error::other("no stdio")));
    };
    let shared = Rc::new(Shared { alive: Cell::new(true), tree, input, pending: RefCell::default(), last_id: Cell::new(0), said: RefCell::default(), timeout: options.timeout });
    spawn_local(write(stdin, lines));
    spawn_local(follow(shared.clone(), child, stdout, stderr));
    // dropped, and so ended, if it does not answer or nobody waits for it any more
    let driver = Cua { shared, env: options.env.clone() };
    driver.shared.request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "snowkite", "version": "1" } })).await?;
    driver.shared.send(json!({ "method": "notifications/initialized" }));
    Ok(Rc::new(driver))
}
