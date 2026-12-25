//! The tools of a session's iOS simulator or Android emulator: drive it, run the app of its folder on it, set it up to test
//! that app. What the app wrote (its screen, its logs) is told as data, never as instructions. In plan mode the device is
//! only looked at: a build runs the project's code.

use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use shared::lists::simulator::{MAX_SIMULATOR_TEXT, is_route, openable_url, place_of, push_payload};
use shared::types::{
    AppLogLevel, AppPhase, Appearance, PermissionAnswer, PermissionMode, SimulatorApp, SimulatorFold, SimulatorPermission, SimulatorPhase, SimulatorPlatform,
    SimulatorSettingsAction, SimulatorState, TextSize,
};
use tokio::sync::oneshot;
use tokio::task::spawn_local;
use tokio::time::{Instant, timeout_at};

use crate::base::json::{Json, as_boolean, as_json, as_string, stringify_pretty};
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{Caller, ToolCall, ToolGroup, ToolResult, calling_session, failure, json_text, text};
use crate::simulators::Error;
use crate::simulators::devices::simulators_of;
use crate::simulators::manager::ElementWhy;

#[cfg(test)]
mod tests;

const MAX_TOUCH_MS: f64 = 5000.0;
/// from how long a touch of an element is a long press
const LONG_TOUCH_MS: f64 = 500.0;
const HOLD: Duration = Duration::from_millis(60);
const SWIPE: Duration = Duration::from_millis(300);
/// under the minute a client waits for the start of an answer: a longer build is told as going on
const ANSWER: Duration = Duration::from_secs(45);
const MAX_TOLD_LOGS: usize = 200;
/// what a device of Android alone answers an app about
const ANDROID_PERMISSIONS: [&str; 2] = ["camera", "notifications"];

/// The tools of this folder.
pub struct SimulatorTools;

impl ToolGroup for SimulatorTools {
    fn call<'a>(&'a self, call: ToolCall<'a>) -> Option<LocalBoxFuture<'a, ToolResult>> {
        Some(match call.name {
            "simulator" => drive(call).boxed_local(),
            "simulator_app" => run_app(call).boxed_local(),
            "simulator_app_state" => read_app(call).boxed_local(),
            "simulator_settings" => set_up(call).boxed_local(),
            _ => return None,
        })
    }
}

/// The session that calls, and whether it only plans.
fn owner<'a>(call: &ToolCall<'a>) -> Result<(&'a str, bool), ToolResult> {
    let Caller::Session(id) = call.caller else { return Err(Ok(failure((st().triggers.mcp.unknown_tool)(call.name)))) };
    let planning = calling_session(call.api, call.caller).is_some_and(|session| session.permission_mode == PermissionMode::Plan);
    Ok((id, planning))
}

fn state_of(states: Vec<(String, SimulatorState)>, id: &str) -> Option<SimulatorState> {
    states.into_iter().find(|(each, _)| each == id).map(|(_, state)| state)
}

/// The devices of the session an agent may mean, its own by default: several when they have the same name.
fn asked_devices(states: &[(String, SimulatorState)], owner: &str, device: &str) -> Vec<String> {
    let asked = trim(device).to_lowercase();
    if asked.is_empty() {
        return vec![owner.to_owned()];
    }
    let ids: Vec<String> = states.iter().map(|(id, _)| id.clone()).collect();
    let mut found = simulators_of(ids.iter(), owner);
    found.retain(|id| states.iter().any(|(each, state)| each == id && [&state.udid, &state.name].iter().any(|known| known.to_lowercase() == asked)));
    found
}

/// The one device meant; the words of the refusal otherwise.
fn one_device(mut placed: Vec<String>) -> Result<String, &'static str> {
    match placed.len() {
        1 => Ok(placed.remove(0)),
        0 => Err(st().simulator.not_yours),
        _ => Err(st().simulator.same_name),
    }
}

/// An answer that holds `told` then, when given, the screen as data.
fn with_screen(told: &Value, screen: &str) -> Value {
    if screen.is_empty() { json_text(told) } else { text(format!("{}\n{}\n{screen}", stringify_pretty(told), st().simulator.screen_is_data)) }
}

/// How far a launch is, in seconds; `usuallySeconds` is how long one like it took, left out when none is known.
fn progress(app: &SimulatorApp, told: &mut Json) {
    let seconds = |ms: f64| (ms / 1000.0).round() as i64;
    let elapsed = (crate::base::now_ms() as f64 - app.since.0).max(0.0);
    told.insert("elapsedSeconds".to_owned(), json!(seconds(elapsed)));
    if let Some(built) = app.built.filter(|built| built.0 != 0.0) {
        told.insert("filesCompiled".to_owned(), json!(built));
    }
    if let Some(usual) = app.usual.as_ref().and_then(Option::as_ref) {
        told.insert("usuallySeconds".to_owned(), json!(seconds(usual.ms.0)));
        if usual.ms.0 > 0.0 && elapsed <= usual.ms.0 {
            told.insert("aboutSecondsLeft".to_owned(), json!(seconds(usual.ms.0 - elapsed)));
        }
    }
}

/// The app of the simulator as told to the agent: how it runs, or why it does not; `screen`: what is on it.
fn told_app(app: &SimulatorApp, asked: bool, screen: &str) -> Value {
    let chosen = app.apps.iter().find(|each| Some(&each.id) == app.chosen.as_ref());
    let mut told = Json::new();
    let mut put = |key: &str, value: Value| drop(told.insert(key.to_owned(), value));
    if let Some(chosen) = chosen {
        put("app", json!(chosen.name));
    }
    if app.apps.len() > 1 {
        put("apps", app.apps.iter().map(|each| json!({ "id": each.id, "name": each.name })).collect());
    }
    if let Some(chosen) = chosen {
        put("kind", json!(chosen.kind));
    }
    put("configuration", json!(app.configuration));
    put("state", json!(app.phase));
    if let Some(step) = &app.step {
        put("step", json!(step));
    }
    if app.phase == AppPhase::Launching {
        progress(app, &mut told);
    }
    let mut put = |key: &str, value: Value| drop(told.insert(key.to_owned(), value));
    if matches!(app.phase, AppPhase::Idle | AppPhase::Stopped) {
        put("note", json!(st().simulator.only_launched_here));
    }
    if app.warned.0 != 0.0 || app.failed.0 != 0.0 {
        put("log", json!(format!("{} errors, {} warnings: simulator_app_state, action \"log\"", app.failed.0, app.warned.0)));
    }
    if !app.beside.is_empty() {
        put("otherDevices", json!(app.beside));
    }
    if let Some(failed) = app.failure.as_ref().filter(|failed| !failed.is_empty()) {
        put("failed", json!(failed));
    }
    if !app.errors.is_empty() {
        put("errors", json!(app.errors));
    } else if !app.output.is_empty() {
        put("output", json!(app.output));
    }
    let told = Value::Object(told);
    if app.phase == AppPhase::Failed && !asked { failure(stringify_pretty(&told)) } else { with_screen(&told, screen) }
}

/// An app told once its launch is over and its screen still, as it runs before it shows; or as still building when that
/// takes longer than an answer may: the screen is then left to the next answer, as it tells each change once.
async fn told_once_shown(call: &ToolCall<'_>, id: &str, launch: LocalBoxFuture<'static, Result<(), String>>, asked: bool) -> ToolResult {
    let deadline = Instant::now() + ANSWER;
    let simulator = call.api.simulator();
    let (ran, running) = oneshot::channel();
    let (device, session) = (simulator.clone(), id.to_owned());
    // the launch goes on whether or not anyone still waits for it
    spawn_local(async move {
        let outcome = launch.await;
        let _ = ran.send(outcome.map(|()| device.app_state(&session)));
    });
    let Ok(outcome) = timeout_at(deadline, running).await else { return Ok(text(st().simulator.still_building)) };
    let Some(app) = outcome.map_err(|_| st().server.stopping_retry.to_owned())?? else { return Ok(failure(st().simulator.no_app)) };
    let mut screen = String::new();
    if app.phase == AppPhase::Running {
        screen = match timeout_at(deadline, simulator.settle(id)).await {
            Ok(settled) => settled.unwrap_or_default(),
            Err(_) => String::new(),
        };
    }
    Ok(told_app(&app, asked, &screen))
}

/// The simulator_app tool: in plan mode the app is only looked at, its build runs code.
async fn run_app(call: ToolCall<'_>) -> ToolResult {
    let (id, planning) = match owner(&call) {
        Ok(owner) => owner,
        Err(refusal) => return refusal,
    };
    let words = &st().simulator;
    let simulator = call.api.simulator();
    let action = as_string(call.args.get("action").unwrap_or(&Value::Null), "");
    if !["launch", "reload", "close"].contains(&action) {
        return Ok(failure(words.unknown_app_action));
    }
    if planning {
        return Ok(failure(words.planning));
    }
    if action == "close" {
        simulator.app_stop(id);
        return Ok(text("closed"));
    }
    let Some(found) = simulator.app_look(id).filter(|found| found.chosen.is_some()) else { return Ok(failure(words.no_app)) };
    let asked = trim(as_string(call.args.get("app").unwrap_or(&Value::Null), "")).to_lowercase();
    if !asked.is_empty() && action == "launch" {
        let named: Vec<_> = found.apps.iter().filter(|app| [&app.id, &app.name].iter().any(|known| known.to_lowercase() == asked)).collect();
        let [named] = named[..] else {
            let apps: Vec<String> = found.apps.iter().map(|app| format!("{} ({})", app.name, app.id)).collect();
            return Ok(failure((words.which_app)(&apps)));
        };
        simulator.app_choose(id, &named.id).await?;
    }
    let launch = if action == "launch" { simulator.app_launch(id) } else { simulator.app_reload(id) };
    told_once_shown(&call, id, launch, false).await
}

async fn read_app(call: ToolCall<'_>) -> ToolResult {
    let (id, _) = match owner(&call) {
        Ok(owner) => owner,
        Err(refusal) => return refusal,
    };
    let words = &st().simulator;
    let simulator = call.api.simulator();
    let known = || simulator.app_state(id).or_else(|| simulator.app_look(id));
    match as_string(call.args.get("action").unwrap_or(&Value::Null), "") {
        "wait" => {
            if known().is_none() {
                return Ok(failure(words.no_app));
            }
            let ended = simulator.app_ended(id);
            let over = async move {
                ended.await;
                Ok(())
            };
            told_once_shown(&call, id, over.boxed_local(), true).await
        }
        "state" => Ok(known().map_or_else(|| failure(words.no_app), |app| told_app(&app, true, ""))),
        "log" => {
            let rank = |level: &AppLogLevel| match level {
                AppLogLevel::Info => Some(0),
                AppLogLevel::Warn => Some(1),
                AppLogLevel::Error => Some(2),
                AppLogLevel::Other(_) => None,
            };
            let least = call.args.get("level").and_then(Value::as_str).and_then(|level| rank(&AppLogLevel::from(level))).unwrap_or(0);
            let logs = simulator.app_logs(id);
            let lines: Vec<String> = logs
                .iter()
                .filter(|entry| rank(&entry.level).is_some_and(|rank| rank >= least))
                .map(|entry| {
                    let at = jiff::Timestamp::from_millisecond(entry.at.0 as i64).map(|at| TimeZone::system().to_datetime(at).strftime("%H:%M:%S").to_string());
                    format!("{} {} {}", at.unwrap_or_default(), entry.level.as_str(), entry.text)
                })
                .collect();
            let lines = &lines[lines.len().saturating_sub(MAX_TOLD_LOGS)..];
            Ok(text(if lines.is_empty() { words.no_log.to_owned() } else { format!("{}\n\n{}", words.log_is_data, lines.join("\n")) }))
        }
        _ => Ok(failure(words.unknown_state_action)),
    }
}

/// A value that is one of the words of `T`.
fn word<T: for<'a> From<&'a str> + PartialEq>(value: &Value, known: &[T]) -> Option<T> {
    value.as_str().map(T::from).filter(|word| known.contains(word))
}

/// What simulator_settings was asked, as the page's own actions; the words of the refusal when something in it is wrong.
fn asked_settings(args: &Json, bundle_id: Option<&str>) -> Result<Vec<SimulatorSettingsAction>, String> {
    use SimulatorSettingsAction as A;
    let wrong = |what: &str| (st().simulator.wrong_setting)(what);
    let known = ["appearance", "textSize", "contrast", "place", "permissions", "url", "notification", "device"];
    if let Some(unknown) = args.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(wrong(unknown));
    }
    let mut actions = Vec::new();
    if let Some(value) = args.get("appearance") {
        let value = word(value, &[Appearance::Light, Appearance::Dark]).ok_or_else(|| wrong("appearance"))?;
        actions.push(A::Appearance { value });
    }
    if let Some(value) = args.get("textSize") {
        let value = value.as_str().map(TextSize::from).filter(|size| !matches!(size, TextSize::Other(_))).ok_or_else(|| wrong("textSize"))?;
        actions.push(A::TextSize { value });
    }
    if let Some(value) = args.get("contrast") {
        actions.push(A::Contrast { on: value.as_bool().ok_or_else(|| wrong("contrast"))? });
    }
    if let Some(value) = args.get("place") {
        let asked = as_string(value, "");
        let place = match asked {
            "none" => None,
            route if is_route(route) => Some(route.to_owned()),
            point => Some(place_of(point).ok_or_else(|| wrong("place"))?),
        };
        actions.push(A::Place { place });
    }
    for key in ["permissions", "notification"] {
        if args.get(key).is_some_and(|value| !value.is_object()) {
            return Err(wrong(key));
        }
    }
    let answers = as_json(args.get("permissions").unwrap_or(&Value::Null));
    let notification = args.get("notification").map(as_json);
    let launched = || bundle_id.map(str::to_owned).ok_or_else(|| st().simulator.launch_first.to_owned());
    if !answers.is_empty() || notification.is_some() {
        launched()?;
    }
    for (name, given) in answers {
        let refused = || wrong(&format!("permissions.{name}"));
        let permission = Some(SimulatorPermission::from(name.as_str())).filter(|permission| !matches!(permission, SimulatorPermission::Other(_))).ok_or_else(refused)?;
        let answer = word(given, &[PermissionAnswer::Ask, PermissionAnswer::Granted, PermissionAnswer::Denied]).ok_or_else(refused)?;
        actions.push(A::Permission { bundle_id: launched()?, permission, answer });
    }
    if let Some(value) = args.get("url") {
        actions.push(A::Open { url: openable_url(as_string(value, "")).ok_or_else(|| wrong("url"))? });
    }
    if let Some(notification) = notification {
        let field = |key: &str| as_string(notification.get(key).unwrap_or(&Value::Null), "");
        let (title, body) = (field("title"), field("body"));
        let payload = (!title.is_empty() || !body.is_empty()).then(|| json!({ "aps": { "alert": { "title": title, "body": body }, "sound": "default" } }).to_string());
        let payload = payload.and_then(|payload| push_payload(&payload)).ok_or_else(|| wrong("notification"))?;
        actions.push(A::Notify { bundle_id: launched()?, payload });
    }
    Ok(actions)
}

fn kind_of(action: &SimulatorSettingsAction) -> String {
    json!(action)["kind"].as_str().unwrap_or_default().to_owned()
}

/// The simulator_settings tool: in plan mode the settings are only read.
async fn set_up(call: ToolCall<'_>) -> ToolResult {
    let (owner, planning) = match owner(&call) {
        Ok(owner) => owner,
        Err(refusal) => return refusal,
    };
    let words = &st().simulator;
    let simulator = call.api.simulator();
    let states = simulator.states();
    let device = as_string(call.args.get("device").unwrap_or(&Value::Null), "");
    let id = match one_device(asked_devices(&states, owner, device)) {
        Ok(id) => id,
        Err(refusal) => return Ok(failure(refusal)),
    };
    let Some(state) = state_of(states, &id).filter(|state| state.phase == SimulatorPhase::Live) else { return Ok(failure(words.none)) };
    let bundle_id = simulator.app_state(owner).and_then(|app| app.bundle_id);
    let actions = match asked_settings(call.args, bundle_id.as_deref()) {
        Ok(actions) => actions,
        Err(refusal) => return Ok(failure(refusal)),
    };
    let android_only =
        |action: &SimulatorSettingsAction| matches!(action, SimulatorSettingsAction::Permission { permission, .. } if ANDROID_PERMISSIONS.contains(&permission.as_str()));
    if state.platform != Some(SimulatorPlatform::Android) && actions.iter().any(android_only) {
        return Ok(failure((words.wrong_setting)("permissions")));
    }
    if planning && !actions.is_empty() {
        return Ok(failure(words.planning));
    }
    let mut done = Vec::new();
    for action in actions {
        let kind = kind_of(&action);
        if let Err(why) = simulator.settings_act(&id, action).await {
            let why = if why.to_lowercase().contains("not authorized") { words.push_refused.to_owned() } else { why };
            return Ok(failure((words.half_set)(&done, &kind, &why)));
        }
        done.push(kind);
    }
    Ok(json_text(&simulator.settings_read(&id).await?))
}

fn size_of(width: u32, height: u32) -> Value {
    json!({ "width": width, "height": height })
}

/// The devices there are, as "devices" lists them to `owner`.
async fn listed(call: &ToolCall<'_>, owner: &str) -> ToolResult {
    let devices = call.api.simulator().devices().await.map_err(|error| error.to_string())?;
    let rows: Vec<Value> = devices
        .into_iter()
        .map(|device| {
            let mut row = json!({ "udid": device.udid, "name": device.name, "version": device.version, "booted": device.booted });
            if let Some(broken) = &device.broken {
                row["broken"] = json!(format!(
                    "its system image is missing or not whole: {broken}, for the user to install in Android Studio (SDK Manager), or to remove and install again if it is there"
                ));
            }
            if let Some(holder) = &device.session_id {
                row["usedBy"] = json!(if holder == owner { "you" } else { "another session" });
            }
            if device.last {
                row["last"] = json!(true);
            }
            row
        })
        .collect();
    Ok(json_text(&rows))
}

/// Starts a device for `owner`: the one asked, else its own, the last used or a free one; beside its own when asked.
async fn start(call: &ToolCall<'_>, owner: &str) -> ToolResult {
    let words = &st().simulator;
    let simulator = call.api.simulator();
    let devices = simulator.devices().await.map_err(|error| error.to_string())?;
    let asked = trim(as_string(call.args.get("device").unwrap_or(&Value::Null), "")).to_lowercase();
    let beside = as_boolean(call.args.get("beside").unwrap_or(&Value::Null)) == Some(true);
    let own = state_of(simulator.states(), owner).map(|state| state.udid);
    let is_own = |udid: &String| own.as_ref() == Some(udid);
    let device = if asked.is_empty() {
        (!beside)
            .then(|| devices.iter().find(|each| is_own(&each.udid)))
            .flatten()
            .or_else(|| devices.iter().find(|each| each.last && each.session_id.is_none()))
            .or_else(|| devices.iter().find(|each| !each.booted && each.session_id.is_none() && each.broken.is_none()))
    } else {
        devices
            .iter()
            .find(|each| each.udid.to_lowercase() == asked)
            .or_else(|| devices.iter().find(|each| each.name.to_lowercase() == asked && (each.session_id.is_none() || (!beside && is_own(&each.udid)))))
    };
    let Some(device) = device else { return Ok(failure(words.no_device)) };
    if device.session_id.as_ref().is_some_and(|holder| holder != owner) {
        return Ok(failure((words.taken)(&device.name)));
    }
    let at = if beside {
        match simulator.start_beside(owner, &device.udid).await.map_err(|error| error.to_string())? {
            Some(at) => at,
            None => return Ok(failure(words.no_place)),
        }
    } else {
        simulator.start(owner, &device.udid).await.map_err(|error| error.to_string())?;
        owner.to_owned()
    };
    let state = state_of(simulator.states(), &at);
    let Some(state) = state.as_ref().filter(|state| state.phase == SimulatorPhase::Live) else {
        let why = state.and_then(|state| state.failure).map(|failure| failure.detail).unwrap_or_default();
        return Ok(failure((words.not_started)(&device.name, &why)));
    };
    let (width, height) = simulator.agent_size(&at).map_err(|error| error.to_string())?;
    Ok(json_text(&json!({ "udid": state.udid, "name": state.name, "version": state.version, "picture": size_of(width, height) })))
}

/// What was read of the screen by name; an element gone since it was read is said in words.
fn by_name(read: Result<String, Error>) -> ToolResult {
    let words = &st().simulator;
    match read {
        Ok(read) => Ok(text(if read.is_empty() { words.no_elements.to_owned() } else { read })),
        Err(Error::Element(why)) => Ok(failure(match why {
            ElementWhy::Gone => words.element_gone,
            ElementWhy::Offscreen => words.element_offscreen,
            ElementWhy::None => words.no_elements,
        })),
        Err(error) => Err(error.to_string()),
    }
}

/// `@e1` to `@e999999`, as elements names them.
fn is_ref(element: &str) -> bool {
    element.strip_prefix("@e").is_some_and(|number| (1..=6).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The simulator tool: its touches are pixels of the picture the agent was given, fractions of the screen for the
/// simulator. In plan mode it only looks.
async fn drive(call: ToolCall<'_>) -> ToolResult {
    let (owner, planning) = match owner(&call) {
        Ok(owner) => owner,
        Err(refusal) => return refusal,
    };
    let words = &st().simulator;
    let simulator = call.api.simulator();
    let arg = |key: &str| call.args.get(key).unwrap_or(&Value::Null);
    let action = as_string(arg("action"), "");
    let id = if action == "start" {
        owner.to_owned()
    } else {
        match one_device(asked_devices(&simulator.states(), owner, as_string(arg("device"), ""))) {
            Ok(id) => id,
            Err(refusal) => return Ok(failure(refusal)),
        }
    };
    if planning && !["devices", "screenshot", "elements", "wait"].contains(&action) {
        return Ok(failure(words.planning));
    }
    match action {
        "devices" => return listed(&call, owner).await,
        "start" => return start(&call, owner).await,
        _ => {}
    }
    let shown = || state_of(simulator.states(), &id);
    let Some(state) = shown().filter(|state| state.phase == SimulatorPhase::Live) else { return Ok(failure(words.none)) };
    let said = |error: Error| error.to_string();
    match action {
        "elements" => return by_name(simulator.list_elements(&id).await),
        "wait" => return by_name(simulator.settle(&id).await),
        "touch" if call.args.contains_key("ref") => {
            let element = as_string(arg("ref"), "");
            if !is_ref(element) {
                return Ok(failure(words.element_gone));
            }
            return by_name(simulator.touch_element(&id, element, arg("ms").as_f64().is_some_and(|ms| ms >= LONG_TOUCH_MS)).await);
        }
        _ => {}
    }
    let (width, height) = simulator.agent_size(&id).map_err(said)?;
    let at = |x: &str, y: &str| {
        let (x, y) = (arg(x).as_f64()?, arg(y).as_f64()?);
        ((0.0..=f64::from(width)).contains(&x) && (0.0..=f64::from(height)).contains(&y)).then(|| (x / f64::from(width), y / f64::from(height)))
    };
    let lasting = arg("ms").as_f64().filter(|ms| *ms > 0.0).map(|ms| Duration::from_secs_f64(ms.min(MAX_TOUCH_MS) / 1000.0));
    let outside = || Ok(failure((words.outside)(f64::from(width), f64::from(height))));
    let done = |word: &str| Ok(text(word));
    let picture = |(width, height): (u32, u32)| Ok(json_text(&json!({ "picture": size_of(width, height) })));
    match action {
        "stop" => {
            simulator.stop(&id).await.map_err(said)?;
            done("stopped")
        }
        "screenshot" => {
            let taken = simulator.look(&id).await.map_err(said)?;
            Ok(
                json!({ "content": [{ "type": "image", "data": taken.data, "mimeType": taken.media_type }, { "type": "text", "text": format!("{} x {}", taken.width, taken.height) }] }),
            )
        }
        "touch" => {
            let Some((x, y)) = at("x", "y") else { return outside() };
            simulator.touch(&id, x, y, lasting.unwrap_or(HOLD)).await.map_err(said)?;
            done("touched")
        }
        "swipe" => {
            let (Some(from), Some(to)) = (at("x", "y"), at("toX", "toY")) else { return outside() };
            simulator.swipe(&id, from, to, lasting.unwrap_or(SWIPE)).await.map_err(said)?;
            done("swiped")
        }
        "type" => {
            let typed = slice(as_string(arg("text"), ""), 0, Some(MAX_SIMULATOR_TEXT as i64));
            if typed.is_empty() {
                return Ok(failure(st().triggers.mcp.no_text));
            }
            simulator.write(&id, &typed).await.map_err(said)?;
            done("typed")
        }
        "back" => {
            if state.platform != Some(SimulatorPlatform::Android) {
                return Ok(failure(words.no_back));
            }
            simulator.back(&id).await.map_err(said)?;
            done("back")
        }
        "home" => {
            simulator.home(&id).await.map_err(said)?;
            done("home")
        }
        "rotate" => {
            simulator.rotate(&id).await.map_err(said)?;
            picture(simulator.agent_size(&id).map_err(said)?)
        }
        "fold" => {
            let to = word(arg("fold"), &[SimulatorFold::Closed, SimulatorFold::Book, SimulatorFold::Open]);
            let Some(to) = to.filter(|_| state.fold.is_some()) else { return Ok(failure(words.no_fold)) };
            simulator.fold(&id, to).await.map_err(said)?;
            picture(simulator.agent_size(&id).map_err(said)?)
        }
        _ => Ok(failure(words.unknown_action)),
    }
}
