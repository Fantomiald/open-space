//! One field, or one object inside a message. What returns an `Option` refuses with `None`, and the whole message goes.

use serde_json::Value;
use shared::accounts::agents::{is_agent_id, stored_choices};
use shared::accounts::mods::{MAX_MOD_DESCRIPTION, MAX_MOD_ENV, MAX_MOD_NAME, MOD_ICONS, MOD_REFRESH, is_mod_store_name};
use shared::accounts::providers::is_worker_cli;
use shared::accounts::secrets::{MAX_SECRET_LENGTH, MAX_SECRETS, is_paste_scope, is_secret_name};
use shared::accounts::tools::{TOOL_LOGOS, is_logo_picture};
use shared::automation::triggers::is_account_id;
use shared::automation::triggers::is_trigger_id;
use shared::lists::js;
use shared::lists::simulator::{MAX_MEDIA, MAX_SIMULATOR_TEXT, is_app_upload, is_bundle_id, is_route, is_udid, openable_url, place_of, push_payload};
use shared::lists::tickets::parse_ticket;
use shared::types::{
    AppConfiguration, Appearance, Background, BrowserAction, BrowserFormat, BrowserInput, CleanedBranch, Effort, FileAction, ImageType, ImageUpload, Isolate, KeyEvent,
    ModEnvValue, ModFileAsked, ModSettings, MouseButton, MouseEvent, Num, OpenedFile, PartialPreferences, PasteScope, PermissionAnswer, PermissionMode, Preferences, Record,
    Secret, SecretEntry, SessionOptions, SimulatorAction, SimulatorAppAction, SimulatorFold, SimulatorInput, SimulatorKey, SimulatorPermission, SimulatorSettingsAction, TextSize,
    TouchType, Trust, VaultScope,
};

use super::{MAX_IMAGES, MAX_NAME, MAX_TEXT};
use crate::base::{json, text};
use crate::files::explorer::files::is_entry_name;
use crate::files::guard::attachments::image_extension;
use crate::files::guard::uploads::{MAX_FILES, is_upload_id};
use crate::sessions::store::conversations::is_conversation_id;
use crate::settings::preferences::default_preferences;

/// The longest real path a file of a mod is answered about.
const MAX_REAL_PATH: usize = 4096;
/// The size of a picture in base64 (Claude takes 5 MB a picture; the page shrinks them first).
const MAX_IMAGE_BASE64: usize = 5 * 1024 * 1024 * 4 / 3;

// ── Strings ─────────────────────────────────────────────────────────────────

/// A string of at most `max` units of UTF-16.
pub(super) fn bounded(value: &Value, max: usize) -> Option<String> {
    value.as_str().filter(|text| text::len(text) <= max).map(str::to_owned)
}

/// [`bounded`], and not empty.
pub(super) fn filled(value: &Value, max: usize) -> Option<String> {
    bounded(value, max).filter(|text| !text.is_empty())
}

/// [`bounded`] as sent, then trimmed, and something is left.
pub(super) fn trimmed(value: &Value, max: usize) -> Option<String> {
    bounded(value, max).map(|text| text::trim(&text).to_owned()).filter(|text| !text.is_empty())
}

/// A string `check` takes.
pub(super) fn matching(value: &Value, check: impl Fn(&str) -> bool) -> Option<String> {
    value.as_str().filter(|text| check(text)).map(str::to_owned)
}

/// One of the words of `known`.
pub(super) fn word<T: for<'a> From<&'a str>>(value: &Value, known: &[&str]) -> Option<T> {
    value.as_str().filter(|text| known.contains(text)).map(T::from)
}

pub(super) fn identifier(value: &Value) -> Option<String> {
    matching(value, |id| js::is_id(id, 100))
}

/// An id or a secret of `length` characters of base64url.
pub(super) fn is_drawn(text: &str, length: usize) -> bool {
    text.len() == length && js::is_id(text, length)
}

pub(super) fn is_key_id(id: &str) -> bool {
    js::is_id(id, 64)
}

fn is_hex(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The version of a file or of a note, as it was read.
pub(super) fn is_version(version: &str) -> bool {
    version.len() == 16 && is_hex(version)
}

/// A commit's name as git prints it (sha-1 or sha-256).
fn is_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && is_hex(commit)
}

/// `provider/model` and `model:tag` are what some agents list; never what could be read as a flag.
fn is_model(model: &str) -> bool {
    model.len() <= 100 && model.starts_with(|first: char| first.is_ascii_alphanumeric()) && model.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._:/[]-".contains(&byte))
}

/// A local branch's name as git takes it (git check-ref-format: accents and other letters are fine): no control
/// character, space, ~ ^ : ? * [ or backslash, no "..", "@{" or "//", not starting with "-" or "/", not ending with
/// "/", "." or ".lock". Only ever compared with the server's own lists, and passed to git as one argument.
fn is_branch_name(name: &str) -> bool {
    !name.is_empty()
        && text::len(name) <= 200
        && !name.contains(|c: char| c <= ' ' || "\u{7f}~^:?*[\\".contains(c))
        && !name.starts_with(['-', '/'])
        && !["..", "@{", "//"].iter().any(|refused| name.contains(refused))
        && !["/", ".", ".lock"].iter().any(|refused| name.ends_with(refused))
}

// ── Paths ───────────────────────────────────────────────────────────────────

/// A path from a session's folder, as the explorer sends it ("/" between names, '' for the folder itself): no ".." nor
/// absolute path.
pub fn relative_path(value: &str) -> Option<&str> {
    let inside = text::len(value) <= 1024 && !value.contains(['\0', '\\']) && !value.starts_with('/') && value.split('/').all(|name| name != ".." && name != ".");
    inside.then(|| value.trim_end_matches('/'))
}

/// A folder of the session's, its own included.
pub(super) fn folder(value: &Value) -> Option<String> {
    relative_path(value.as_str()?).map(str::to_owned)
}

/// Something inside the session's folder, never the folder itself.
pub(super) fn path_of(value: &Value) -> Option<String> {
    folder(value).filter(|path| !path.is_empty())
}

pub(super) fn opened_file(raw: &Value) -> Option<OpenedFile> {
    let line = optional(raw, "line", |line| whole(line).filter(|line| (1.0..=f64::from(u32::MAX)).contains(line)).map(Num))?;
    Some(OpenedFile { root: optional(raw, "root", |root| filled(root, 4096))?, path: path_of(&raw["path"])?, line })
}

pub(super) fn file_action(raw: &Value) -> Option<FileAction> {
    let name = || matching(&raw["name"], is_entry_name);
    Some(match raw["kind"].as_str()? {
        "newFile" => FileAction::NewFile { folder: folder(&raw["folder"])?, name: name()? },
        "newFolder" => FileAction::NewFolder { folder: folder(&raw["folder"])?, name: name()? },
        "rename" => FileAction::Rename { path: path_of(&raw["path"])?, name: name()? },
        "delete" => FileAction::Delete { path: path_of(&raw["path"])? },
        _ => return None,
    })
}

// ── Numbers and lists ───────────────────────────────────────────────────────

/// A whole number, zero or more.
pub(super) fn whole(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.fract() == 0.0 && *number >= 0.0)
}

/// What `parse` reads of a field that may be left out: `None` when it is there and wrong. A `null` is there.
pub(super) fn optional<T>(raw: &Value, key: &str, parse: impl FnOnce(&Value) -> Option<T>) -> Option<Option<T>> {
    match raw.get(key) {
        Some(value) => parse(value).map(Some),
        None => Some(None),
    }
}

/// A list of at most `max` items, every one of them right.
pub(super) fn list_of<T>(value: &Value, max: usize, parse: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value.as_array().filter(|list| list.len() <= max)?.iter().map(parse).collect()
}

// ── A message of a session, and what a session is asked for ─────────────────

/// The upload ids of the files sent with a message: `Some(None)` when there are none.
pub(super) fn files(raw: Option<&Value>) -> Option<Option<Vec<String>>> {
    let Some(raw) = raw else { return Some(None) };
    let ids = list_of(raw, MAX_FILES, |id| matching(id, is_upload_id))?;
    Some(Some(ids).filter(|ids| !ids.is_empty()))
}

/// Base64 as the page writes it: `^[A-Za-z0-9+/]+={0,2}$`.
fn is_base64(data: &str) -> bool {
    let digits = data.strip_suffix('=').map_or(data, |rest| rest.strip_suffix('=').unwrap_or(rest));
    data.len() <= MAX_IMAGE_BASE64 && !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')
}

fn image(raw: &Value) -> Option<ImageUpload> {
    let media_type = ImageType::from(raw["mediaType"].as_str()?);
    // the kinds Snowkite keeps are the ones it has an extension for
    image_extension(&media_type)?;
    let data = matching(&raw["data"], is_base64)?;
    Some(ImageUpload { media_type, data })
}

/// The pictures of a message: `Some(None)` when there are none, `None` when something is wrong with them.
pub(super) fn images(raw: Option<&Value>) -> Option<Option<Vec<ImageUpload>>> {
    let Some(raw) = raw else { return Some(None) };
    let images = list_of(raw, MAX_IMAGES, image)?;
    Some(Some(images).filter(|images| !images.is_empty()))
}

/// Question text to answer, both bounded.
pub(super) fn answers(raw: &Value, max: usize) -> Option<Record<String>> {
    let entries = raw.as_object().filter(|entries| (1..=max).contains(&entries.len()))?;
    let answers: Vec<(&String, String)> = entries
        .iter()
        .map(|(question, answer)| (text::len(question) <= MAX_TEXT).then_some(()).and(bounded(answer, MAX_TEXT)).map(|answer| (question, answer)))
        .collect::<Option<_>>()?;
    // "__proto__" sets the prototype of node's object: it is no key there either
    Some(answers.into_iter().filter(|(question, _)| *question != "__proto__").map(|(question, answer)| (question.clone(), answer)).collect())
}

/// A model's name, `''` for the default.
pub(super) fn model(value: &Value) -> Option<String> {
    matching(value, |model| model.is_empty() || is_model(model))
}

pub(super) fn effort(value: &Value) -> Option<Effort> {
    word(value, &["low", "medium", "high", "xhigh", "max"])
}

pub(super) fn permission_mode(value: &Value) -> Option<PermissionMode> {
    word(value, &["auto", "acceptEdits", "manual", "plan"])
}

fn isolate(raw: &Value) -> Option<Isolate> {
    raw.as_object()?;
    let number = |value: &Value| value.as_f64().filter(|number| number.fract() == 0.0 && (1.0..1e9).contains(number)).map(Num);
    Some(Isolate {
        base: optional(raw, "base", |base| matching(base, is_branch_name))?,
        worktree: optional(raw, "worktree", |folder| filled(folder, 4096))?,
        pull: optional(raw, "pull", number)?,
    })
}

pub(super) fn session_options(raw: &Value) -> Option<SessionOptions> {
    Some(SessionOptions {
        cwd: filled(&raw["cwd"], 1000)?,
        model: optional(raw, "model", model)?,
        provider_model: optional(raw, "providerModel", model)?,
        provider_options: raw.get("providerOptions").and_then(stored_choices),
        ticket: optional(raw, "ticket", parse_ticket)?,
        effort: optional(raw, "effort", effort)?,
        ultracode: optional(raw, "ultracode", Value::as_bool)?,
        fast_mode: optional(raw, "fastMode", Value::as_bool)?,
        permission_mode: optional(raw, "permissionMode", permission_mode)?,
        r#ref: optional(raw, "ref", |value| matching(value, |id| js::is_id(id, 64)))?,
        name: optional(raw, "name", |value| bounded(value, MAX_NAME))?,
        text: optional(raw, "text", |value| bounded(value, MAX_TEXT))?,
        trust: optional(raw, "trust", |value| word::<Trust>(value, &["folder", "restricted"]))?,
        images: images(raw.get("images"))?,
        files: files(raw.get("files"))?,
        resume_id: optional(raw, "resumeId", |value| matching(value, is_conversation_id))?,
        isolate: optional(raw, "isolate", isolate)?,
        provider: optional(raw, "provider", |value| matching(value, |provider| provider == "claude" || is_worker_cli(provider)))?,
        account: optional(raw, "account", |value| matching(value, is_account_id))?,
        agent: optional(raw, "agent", |value| matching(value, is_agent_id))?,
        background: optional(raw, "background", |value| word::<Background>(value, &["pipeline", "automation", "dashboard"]))?,
    })
}

/// `{ ...DEFAULT_PREFERENCES, ...changes }`.
pub(super) fn over_the_defaults(home: &str, changes: &PartialPreferences) -> Option<Preferences> {
    let mut all = serde_json::to_value(default_preferences(home)).ok()?;
    let changes = serde_json::to_value(changes).ok()?;
    all.as_object_mut()?.extend(changes.as_object()?.clone());
    serde_json::from_value(all).ok()
}

// ── Keys ────────────────────────────────────────────────────────────────────

/// A key's value: never trimmed, a token is taken as pasted.
pub(super) fn key_value(value: &Value) -> Option<Secret> {
    filled(value, MAX_SECRET_LENGTH).map(Secret::from)
}

/// A key given in the box: a variable name and a value.
pub(super) fn secret_entry(raw: &Value) -> Option<SecretEntry> {
    let scope = optional(raw, "scope", |scope| matching(scope, is_paste_scope))?;
    let scope = scope.filter(|scope| scope != "session").map(|scope| PasteScope::from(scope.as_str()));
    Some(SecretEntry { name: matching(&raw["name"], is_secret_name)?, value: key_value(&raw["value"])?, scope })
}

pub(super) fn secret_names(raw: &Value) -> Option<Vec<String>> {
    list_of(raw, MAX_SECRETS, |name| matching(name, is_secret_name))
}

pub(super) fn vault_scope(raw: &Value) -> Option<VaultScope> {
    match raw["kind"].as_str()? {
        "all" => Some(VaultScope::All),
        "project" => Some(VaultScope::Project { path: bounded(&raw["path"], 4096)? }),
        _ => None,
    }
}

// ── Branches, the browser, mods, terminals ──────────────────────────────────

pub(super) fn cleaned_branch(raw: &Value) -> Option<CleanedBranch> {
    let branch = matching(raw.get("branch")?, |branch| branch.is_empty() || is_branch_name(branch))?;
    let folder = match raw.get("folder")? {
        Value::Null => None,
        folder => Some(bounded(folder, 4096)?),
    };
    if branch.is_empty() && folder.as_deref().is_none_or(str::is_empty) {
        return None;
    }
    // what the page saw of it
    Some(CleanedBranch {
        branch,
        folder,
        head: matching(&raw["head"], is_commit)?,
        dirty: Num(whole(&raw["dirty"])?),
        local_files: optional(raw, "localFiles", |files| list_of(files, 50, |file| bounded(file, 4096)))?.unwrap_or_default(),
        unread: raw["unread"] == true,
    })
}

/// Which browser of the session: its own when not said.
pub(super) fn lane(value: &Value) -> Num {
    Num(whole(value).filter(|lane| *lane < 100.0).unwrap_or(0.0))
}

pub(super) fn browser_action(raw: &Value) -> Option<BrowserAction> {
    let tab = || filled(&raw["id"], 100);
    Some(match raw["kind"].as_str()? {
        "open" => BrowserAction::Open,
        "back" => BrowserAction::Back,
        "forward" => BrowserAction::Forward,
        "reload" => BrowserAction::Reload,
        "stop" => BrowserAction::Stop,
        "navigate" => BrowserAction::Navigate { url: filled(&raw["url"], 4000)? },
        "tab" => BrowserAction::Tab { id: tab()? },
        "closeTab" => BrowserAction::CloseTab { id: tab()? },
        "format" => BrowserAction::Format { format: word::<BrowserFormat>(&raw["format"], &["desktop", "mobile"])? },
        _ => return None,
    })
}

/// What the user does over the picture of the page: places are fractions of it.
pub(super) fn browser_input(raw: &Value) -> Option<BrowserInput> {
    let place = |key: &str| raw[key].as_f64().filter(|at| (0.0..=1.0).contains(at)).map(Num);
    let modifiers = Num(whole(&raw["modifiers"]).filter(|modifiers| *modifiers <= 15.0).unwrap_or(0.0));
    let delta = |key: &str| Num(raw[key].as_f64().map_or(0.0, |delta| delta.clamp(-10_000.0, 10_000.0)));
    Some(match raw["kind"].as_str()? {
        "mouse" => BrowserInput::Mouse {
            r#type: word::<MouseEvent>(&raw["type"], &["mousePressed", "mouseReleased", "mouseMoved"])?,
            x: place("x")?,
            y: place("y")?,
            button: word::<MouseButton>(&raw["button"], &["left", "middle", "right", "none"])?,
            clicks: Num(raw["clicks"].as_f64().filter(|clicks| clicks.fract() == 0.0).map_or(0.0, |clicks| clicks.clamp(0.0, 3.0))),
            modifiers,
        },
        "wheel" => BrowserInput::Wheel { x: place("x")?, y: place("y")?, dx: delta("dx"), dy: delta("dy") },
        "key" => BrowserInput::Key { r#type: word::<KeyEvent>(&raw["type"], &["keyDown", "keyUp"])?, key: filled(&raw["key"], 40)?, code: bounded(&raw["code"], 40)?, modifiers },
        "text" => BrowserInput::Text { text: filled(&raw["text"], MAX_TEXT)? },
        _ => return None,
    })
}

/// A variable of a mod; a value of `''` keeps the one given before.
fn mod_variable(raw: &Value) -> Option<ModEnvValue> {
    Some(ModEnvValue { name: matching(&raw["name"], is_secret_name)?, value: bounded(&raw["value"], MAX_SECRET_LENGTH)?.into() })
}

/// The variables given to a mod, each name once.
pub(super) fn mod_variables(raw: &Value) -> Option<Vec<ModEnvValue>> {
    let env = list_of(raw, MAX_MOD_ENV, mod_variable)?;
    let twice = env.iter().enumerate().any(|(at, variable)| env[..at].iter().any(|before| before.name == variable.name));
    (!twice).then_some(env)
}

/// A file of a mod as the user was shown it: its name and where it leads.
pub(super) fn mod_file(raw: &Value) -> Option<ModFileAsked> {
    Some(ModFileAsked { name: matching(&raw["name"], is_mod_store_name)?, real: filled(&raw["real"], MAX_REAL_PATH)? })
}

/// A mod's logo: a shipped one, a picture, or `null` for none.
fn logo(raw: &Value) -> Option<Option<String>> {
    if raw.is_null() {
        return Some(None);
    }
    matching(raw, |logo| TOOL_LOGOS.contains(&logo) || is_logo_picture(logo)).map(Some)
}

/// A mod's settings: a name, a known icon and pace, a trigger's id or null for its refresh button, and distinct variables.
pub(super) fn mod_settings(raw: &Value) -> Option<ModSettings> {
    let env = mod_variables(&raw["env"])?;
    let refresh_trigger = raw.get("refreshTrigger")?;
    Some(ModSettings {
        name: trimmed(&raw["name"], MAX_MOD_NAME)?,
        description: text::trim(&bounded(&raw["description"], MAX_MOD_DESCRIPTION)?).to_owned(),
        icon: MOD_ICONS.iter().find(|icon| raw["icon"].as_str() == Some(icon.as_str()))?.clone(),
        logo: optional(raw, "logo", logo)?,
        refresh: Num(raw["refresh"].as_f64().filter(|pace| MOD_REFRESH.contains(pace))?),
        refresh_trigger: if refresh_trigger.is_null() { None } else { Some(matching(refresh_trigger, is_trigger_id)?) },
        env,
    })
}

// ── The simulator ───────────────────────────────────────────────────────────

/// A session, or a device beside its own: `^[\w-]{1,100}(?:\.[12])?$`.
pub(super) fn simulator_at(value: &Value) -> Option<String> {
    matching(value, |id| {
        let session = id.strip_suffix(".1").or_else(|| id.strip_suffix(".2")).unwrap_or(id);
        js::is_id(session, 100)
    })
}

/// A number of the screen, as a fraction of it.
fn place(value: &Value) -> Option<Num> {
    value.as_f64().filter(|at| (0.0..=1.0).contains(at)).map(Num)
}

pub(super) fn simulator_action(raw: &Value) -> Option<SimulatorAction> {
    use SimulatorAction as A;
    let udid = || matching(&raw["udid"], is_udid);
    let beside = raw["beside"] == true;
    Some(match raw["kind"].as_str()? {
        "start" => A::Start { udid: udid()?, beside },
        "copy" => A::Copy { udid: udid()?, beside },
        "fold" => A::Fold { to: word::<SimulatorFold>(&raw["to"], &["closed", "book", "open"])? },
        "stop" => A::Stop,
        "home" => A::Home,
        "back" => A::Back,
        "rotate" => A::Rotate { to: None },
        "devices" => A::Devices,
        "check" => A::Check,
        "elements" => A::Elements,
        "point" => A::Point { x: place(&raw["x"])?, y: place(&raw["y"])?, pick: raw["pick"].as_bool()? },
        "film" => A::Film,
        "cut" => A::Cut,
        "dropVideo" => A::DropVideo,
        "lock" => A::Lock,
        "appSwitcher" => A::AppSwitcher,
        "volumeUp" => A::VolumeUp,
        "volumeDown" => A::VolumeDown,
        _ => return None,
    })
}

pub(super) fn simulator_input(raw: &Value) -> Option<SimulatorInput> {
    use SimulatorInput as I;
    let (x, y) = (|| place(&raw["x"]), || place(&raw["y"]));
    let touch = || word::<TouchType>(&raw["type"], &["begin", "move", "end"]);
    // a scroll, as a fraction of the screen
    let share = |key: &str| Num(raw[key].as_f64().map_or(0.0, |share| share.clamp(-1.0, 1.0)));
    Some(match raw["kind"].as_str()? {
        "touch" => I::Touch { r#type: touch()?, x: x()?, y: y()? },
        "pinch" => I::Pinch { r#type: touch()?, x: x()?, y: y()? },
        "wheel" => I::Wheel { x: x()?, y: y()?, dx: share("dx"), dy: share("dy") },
        "key" => I::Key { key: word::<SimulatorKey>(&raw["key"], &["Enter", "Escape", "Backspace", "Delete", "Tab", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"])? },
        "shortcut" => I::Shortcut { letter: matching(&raw["letter"], |letter| letter.len() == 1 && letter.bytes().all(|byte| byte.is_ascii_lowercase()))? },
        "text" => I::Text { text: filled(&raw["text"], MAX_SIMULATOR_TEXT)? },
        _ => return None,
    })
}

pub(super) fn simulator_app_action(raw: &Value) -> Option<SimulatorAppAction> {
    use SimulatorAppAction as A;
    let bundle_id = || matching(&raw["bundleId"], is_bundle_id);
    Some(match raw["kind"].as_str()? {
        "look" => A::Look,
        "launch" => A::Launch,
        "reload" => A::Reload,
        "stop" => A::Stop,
        "installed" => A::Installed,
        "pick" => A::Pick,
        "clearLog" => A::ClearLog,
        "readLog" => A::ReadLog,
        "choose" => A::Choose {
            app: optional(raw, "app", |app| bounded(app, 1000))?.filter(|app| !app.is_empty()),
            configuration: optional(raw, "configuration", |found| word::<AppConfiguration>(found, &["Debug", "Release"]))?,
            relaunch: optional(raw, "relaunch", Value::as_bool)?,
        },
        "open" => A::Open { bundle_id: bundle_id()? },
        "close" => A::Close { bundle_id: bundle_id()? },
        "uninstall" => A::Uninstall { bundle_id: bundle_id()? },
        "install" => A::Install { upload: matching(&raw["upload"], is_app_upload)? },
        _ => return None,
    })
}

const TEXT_SIZES: [&str; 12] = [
    "extra-small",
    "small",
    "medium",
    "large",
    "extra-large",
    "extra-extra-large",
    "extra-extra-extra-large",
    "accessibility-medium",
    "accessibility-large",
    "accessibility-extra-large",
    "accessibility-extra-extra-large",
    "accessibility-extra-extra-extra-large",
];
const PERMISSIONS: [&str; 10] = ["photos", "location", "contacts", "calendar", "reminders", "microphone", "motion", "media-library", "camera", "notifications"];

pub(super) fn simulator_settings_action(raw: &Value) -> Option<SimulatorSettingsAction> {
    use SimulatorSettingsAction as A;
    let bundle_id = || matching(&raw["bundleId"], is_bundle_id);
    Some(match raw["kind"].as_str()? {
        "read" => A::Read { bundle_id: optional(raw, "bundleId", |id| matching(id, is_bundle_id))? },
        "appearance" => A::Appearance { value: word::<Appearance>(&raw["value"], &["light", "dark"])? },
        "contrast" => A::Contrast { on: raw["on"].as_bool()? },
        "textSize" => A::TextSize { value: word::<TextSize>(&raw["value"], &TEXT_SIZES)? },
        "place" => {
            let asked = &raw["place"];
            let place = match raw.get("place")? {
                Value::Null => None,
                _ => Some(matching(asked, is_route).or_else(|| asked.as_str().and_then(place_of))?),
            };
            A::Place { place }
        }
        "permission" => A::Permission {
            bundle_id: bundle_id()?,
            permission: word::<SimulatorPermission>(&raw["permission"], &PERMISSIONS)?,
            answer: word::<PermissionAnswer>(&raw["answer"], &["ask", "granted", "denied"])?,
        },
        "askAgain" => A::AskAgain { bundle_id: bundle_id()? },
        "notify" => A::Notify { bundle_id: bundle_id()?, payload: raw["payload"].as_str().and_then(push_payload)? },
        "open" => A::Open { url: raw["url"].as_str().and_then(openable_url)? },
        "media" => {
            let uploads: Vec<String> = json::as_array(&raw["uploads"]).iter().filter_map(|upload| bounded(upload, 300)).collect();
            if uploads.is_empty() || uploads.len() > MAX_MEDIA {
                return None;
            }
            A::Media { uploads }
        }
        "erase" => A::Erase,
        _ => return None,
    })
}

/// The size of a terminal as the page measured it: whole numbers, kept inside what a pty takes (a hidden panel measures 0).
pub(super) fn terminal_size(raw: &Value) -> Option<(Num, Num)> {
    // `Math.round`: a half goes up
    let side = |key: &str, min: f64, max: f64| raw[key].as_f64().map(|size| Num((size + 0.5).floor().clamp(min, max)));
    Some((side("cols", 2.0, 500.0)?, side("rows", 1.0, 300.0)?))
}
