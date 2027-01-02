//! The shapes of what a machine sends: each message rebuilt field by field, what is not
//! listed left behind, and every id of a session, a terminal or a question given the machine's prefix.

use serde_json::{Map, Value, json};
use shared::accounts::agents::{is_option_id, stored_options};
use shared::accounts::providers::is_worker_cli;
use shared::types::PartialPreferences;

use self::Need::{May, Must, Or};
use self::Shape::{All, Any, Bool, Check, Custom, Each, Entries, Id, Nullable, Num, Object, Str, Word, Yes};
use crate::agents::specs::limit_question::is_limit_choice;
use crate::files::guard::attachments::is_attachment_name;
use crate::files::guard::uploads::is_upload_id;
use crate::sessions::store::log::MEMORY_LIMIT;
use crate::settings::preferences::{default_preferences, parse_preferences};

/// A machine may send 32 MB of junk, and checking all of it stops this computer's server for as long: what is read of the
/// lists is bounded before anything is checked. One list: twice the longest log a session keeps. All the lists of one
/// message together, however they are nested: many times what a real one holds.
const MAX_LIST: usize = 2 * MEMORY_LIMIT;
const MAX_ITEMS: usize = 50 * MAX_LIST;

/// One message of one machine being read.
pub struct Reading<'a> {
    machine: &'a str,
    /// this computer's, where a folder of the settings starting with `~` is
    home: &'a str,
    /// what is left of `MAX_ITEMS`
    left: usize,
}

/// What a value must be to be kept, and what is kept of it.
pub enum Shape {
    Str,
    Num,
    Bool,
    /// `true`, nothing else
    Yes,
    Word(&'static [&'static str]),
    /// a string that passes
    Check(fn(&str) -> bool),
    /// an id of the machine, given its prefix
    Id,
    Nullable(&'static Shape),
    /// a list that must check out whole, as far as it is read
    All(&'static Shape),
    /// what checks out of a list, the rest dropped
    Each(&'static Shape),
    /// the entries of an object whose name and value check out, the rest dropped
    Entries(&'static Shape, &'static Shape),
    Object(&'static [Field]),
    /// the first of these that takes it
    Any(&'static [Shape]),
    Custom(fn(&mut Reading, &Value) -> Option<Value>),
}

/// Whether an object can do without a field.
pub enum Need {
    Must,
    /// may be left out: one that does not check out is left out too
    May,
    /// takes this when it is missing or does not check out: one odd part must not cost the whole message
    Or(fn(&mut Reading) -> Value),
}

pub type Field = (&'static str, Need, Shape);

impl<'a> Reading<'a> {
    pub fn new(machine: &'a str, home: &'a str) -> Self {
        Self { machine, home, left: MAX_ITEMS }
    }

    fn take(&mut self, found: usize) -> usize {
        let taken = found.min(MAX_LIST).min(self.left);
        self.left -= taken;
        taken
    }

    fn prefixed(&self, id: &str) -> Value {
        format!("{}_{id}", self.machine).into()
    }

    pub fn read(&mut self, shape: &Shape, raw: &Value) -> Option<Value> {
        let kept = |fits: bool| fits.then(|| raw.clone());
        match shape {
            Str => kept(raw.is_string()),
            Num => kept(raw.is_number()),
            Bool => kept(raw.is_boolean()),
            Yes => kept(*raw == Value::Bool(true)),
            Word(words) => kept(raw.as_str().is_some_and(|word| words.contains(&word))),
            Check(passes) => kept(raw.as_str().is_some_and(passes)),
            Id => raw.as_str().filter(|id| is_raw_id(id)).map(|id| self.prefixed(id)),
            Nullable(shape) => {
                if raw.is_null() {
                    Some(Value::Null)
                } else {
                    self.read(shape, raw)
                }
            }
            All(shape) => {
                let items = raw.as_array()?;
                let taken = self.take(items.len());
                // all of them are read, so that what is spent does not depend on where one fails
                let read: Vec<_> = items[..taken].iter().map(|item| self.read(shape, item)).collect();
                read.into_iter().collect::<Option<Vec<_>>>().map(Value::Array)
            }
            Each(shape) => {
                let items = raw.as_array()?;
                let taken = self.take(items.len());
                Some(Value::Array(items[..taken].iter().filter_map(|item| self.read(shape, item)).collect()))
            }
            Entries(name, shape) => {
                let found = raw.as_object()?;
                let taken = self.take(found.len());
                let mut out = Map::new();
                for (key, value) in found.iter().take(taken) {
                    let key = self.read(name, &Value::String(key.clone()));
                    let value = self.read(shape, value);
                    if let (Some(Value::String(key)), Some(value)) = (key, value) {
                        out.insert(key, value);
                    }
                }
                Some(Value::Object(out))
            }
            Object(fields) => {
                let found = raw.as_object()?;
                let (mut out, mut whole) = (Map::new(), true);
                for (name, need, shape) in *fields {
                    match (found.get(*name).and_then(|value| self.read(shape, value)), need) {
                        (Some(value), _) => {
                            out.insert((*name).to_owned(), value);
                        }
                        (None, May) => {}
                        (None, Or(fallback)) => {
                            out.insert((*name).to_owned(), fallback(self));
                        }
                        (None, Must) => whole = false,
                    }
                }
                whole.then_some(Value::Object(out))
            }
            Any(shapes) => shapes.iter().find_map(|shape| self.read(shape, raw)),
            Custom(read) => read(self, raw),
        }
    }
}

/// `^[\w-]{1,91}$`: with the prefix it is still an id (web/messages takes 100 characters of those).
fn is_raw_id(id: &str) -> bool {
    (1..=91).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// A session's browser, by its lane (shared/browser.ts browserId).
fn browser_id(reading: &mut Reading, raw: &Value) -> Option<Value> {
    let id = raw.as_str()?;
    let (session, lane) = id.split_once('.').map_or((id, None), |(session, lane)| (session, Some(lane)));
    let fits = is_raw_id(session) && lane.is_none_or(|lane| (1..=2).contains(&lane.len()) && lane.bytes().all(|byte| byte.is_ascii_digit()));
    fits.then(|| reading.prefixed(id))
}

/// links the page lets the user follow: the web's only
fn is_web_url(url: &str) -> bool {
    let starts = |scheme: &str| url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme));
    starts("http://") || starts("https://")
}

fn lane(_: &mut Reading, raw: &Value) -> Option<Value> {
    raw.as_f64().filter(|lane| lane.fract() == 0.0 && (0.0..=99.0).contains(lane)).map(|_| raw.clone())
}

/// A machine's settings cut to what a user sets by hand: part of `parse_preferences` is quadratic, written for this
/// computer's own page.
fn trimmed(value: &Value, room: &mut usize) -> Value {
    let mut taken = |found: usize| {
        let taken = found.min(500).min(*room);
        *room -= taken;
        taken
    };
    match value {
        Value::Array(items) => {
            let taken = taken(items.len());
            Value::Array(items[..taken].iter().map(|item| trimmed(item, room)).collect())
        }
        Value::Object(fields) => {
            let taken = taken(fields.len());
            Value::Object(fields.iter().take(taken).map(|(key, value)| (key.clone(), trimmed(value, room))).collect())
        }
        other => other.clone(),
    }
}

fn settings(raw: &Value, home: &str) -> PartialPreferences {
    parse_preferences(&trimmed(raw, &mut { MAX_LIST }), home)
}

fn written(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).expect("settings and options are writable as JSON")
}

/// The defaults, and over them what `raw` says. The agents added there come without their command (device_scope), which
/// `parse_preferences` requires: a stand-in for the reading, then none, for nothing of a machine is run here.
fn whole_preferences(raw: &Value, home: &str) -> Value {
    let mut raw = trimmed(raw, &mut { MAX_LIST });
    for agent in raw.get_mut("agents").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(agent) = agent.as_object_mut() {
            agent.insert("command".to_owned(), "-".into());
        }
    }
    let mut found = written(&parse_preferences(&raw, home));
    for agent in found.get_mut("agents").and_then(Value::as_array_mut).into_iter().flatten() {
        agent["command"] = "".into();
    }
    let mut all = written(&default_preferences(home));
    if let (Value::Object(all), Value::Object(found)) = (&mut all, found) {
        all.extend(found);
    }
    all
}

fn preferences(reading: &mut Reading, raw: &Value) -> Option<Value> {
    raw.is_object().then(|| whole_preferences(raw, reading.home))
}

fn claude_settings(reading: &mut Reading, raw: &Value) -> Option<Value> {
    raw.is_object().then(|| settings(&json!({ "claude": raw }), reading.home).claude.map_or_else(|| json!({}), |claude| written(&claude)))
}

/// an agent's own options (effort, speed…), bounded as those a local agent says
fn agent_options(reading: &mut Reading, raw: &Value) -> Option<Value> {
    let listed = reading.read(&Each(&OPTION), raw)?;
    Some(written(&stored_options(&listed)))
}

const STRS: Shape = All(&Str);
const URL: Shape = Check(is_web_url);
/// a picture or page kept under /attachments/
const STORED: Shape = Check(is_attachment_name);
const CLI: Shape = Check(is_worker_cli);
const AGENT: Shape = Any(&[Word(&["claude"]), CLI]);
const RAW_ID: Shape = Check(is_raw_id);
/// where a session is in its conversations, and what going back or asking again left there
const AGENTS_PLACE: Shape = Object(&[("conversations", May, Entries(&Str, &Str)), ("seen", May, Entries(&Str, &Num)), ("handoff", May, QUEUED_RELAY)]);
const PLACE: Shape = Object(&[("conversationId", May, RAW_ID), ("forkOf", May, RAW_ID), ("forkAt", May, RAW_ID), ("resumable", Must, Bool), ("agents", May, AGENTS_PLACE)]);
const REWOUND: Shape = Object(&[("cut", Must, Num), ("place", Must, PLACE), ("checkpoint", May, Num)]);
const VERSION: Shape = Object(&[("from", Must, Num), ("to", Must, Num), ("model", Must, Str), ("place", Must, PLACE), ("cut", May, Num), ("checkpoint", May, Num)]);
const VERSIONS: Shape = Object(&[("shown", Must, Num), ("list", Must, Each(&VERSION))]);
const OPTION_ID: Shape = Check(is_option_id);
const EFFORT: Shape = Word(&["low", "medium", "high", "xhigh", "max"]);
const AGENT_OPTIONS: Shape = Custom(agent_options);

const HUNK: Shape = Object(&[("oldStart", Must, Num), ("newStart", Must, Num), ("lines", Must, STRS)]);
const DIFF: Shape = Object(&[("path", Must, Str), ("created", Must, Bool), ("added", Must, Num), ("removed", Must, Num), ("truncated", May, Yes), ("hunks", Must, All(&HUNK))]);
const CHOICE: Shape = Object(&[("label", Must, Str), ("description", Must, Str)]);
const QUESTION: Shape = Object(&[("question", Must, Str), ("header", Must, Str), ("multiSelect", Must, Bool), ("hint", May, Str), ("options", Must, All(&CHOICE))]);

/// an ask, without the keys of the machine's vault: this computer hands it none and saves none there
macro_rules! ask {
    ($($more:expr),*) => {
        Object(&[
            ("who", Must, Str), ("requestId", Must, Str), ("tool", Must, Str), ("detail", Must, Str), ("canAlways", Must, Bool), ("always", May, STRS),
            ("questions", May, All(&QUESTION)), ("secrets", May, STRS), ("declinable", May, Bool), ("diff", May, DIFF), ("reason", May, Str), ("cause", May, Str),
            $($more),*
        ])
    };
}
const PERMISSION: Shape = ask!();
const SENDER: Shape = Object(&[("id", Must, Str), ("name", Must, Str)]);
const UPLOADED: Shape = Object(&[("id", Must, Check(is_upload_id)), ("name", Must, Str), ("size", Must, Num)]);
const FAILURE: Shape = Object(&[("by", Must, CLI), ("cause", Must, Word(&["limit", "signedOut", "noImage", "error"])), ("reason", Must, Str)]);
const NO_STORED: fn(&mut Reading) -> Value = |_| Value::Null;
const SENT_FILE: Shape =
    Object(&[("title", Must, Str), ("stored", Or(NO_STORED), Nullable(&STORED)), ("image", Must, Bool), ("page", May, Yes), ("video", May, Yes), ("size", Must, Num)]);
const TEST_COUNT: Shape = Object(&[("passed", Must, Num), ("failed", Must, Num)]);
const OUTPUT: Shape = Object(&[("lines", Must, STRS), ("total", Must, Num), ("read", May, Yes), ("image", May, STORED), ("end", May, STRS), ("tests", May, TEST_COUNT)]);
const RESULT_CHECK: Shape =
    Object(&[("command", Must, Str), ("label", May, Str), ("status", Must, Word(&["passed", "failed", "stale", "unseen"])), ("output", May, OUTPUT), ("fixed", May, Yes)]);
const RESULT_CARD: Shape = Object(&[("title", Must, Str), ("labels", Must, STRS), ("checks", Must, All(&RESULT_CHECK))]);
const PLAN_ITEM: Shape = Object(&[("text", Must, Str), ("status", Must, Word(&["pending", "in_progress", "completed"]))]);
const RELAY: Shape = Object(&[("to", Must, CLI), ("failure", Must, FAILURE)]);
const GENERATED: Shape = Object(&[("by", Must, CLI), ("prompt", Must, Str), ("width", May, Num), ("height", May, Num), ("run", May, Str)]);

/// One kind of thread event: `k` and its fields.
macro_rules! event {
    ($($field:expr),*) => {
        Object(&[("k", Must, Str), $($field),*])
    };
}

fn event(reading: &mut Reading, raw: &Value) -> Option<Value> {
    const START: Shape = event!(
        ("text", Must, Str),
        ("images", May, Each(&STORED)),
        ("files", May, Each(&UPLOADED)),
        ("handoff", May, Yes),
        ("quiet", May, Yes),
        ("sender", May, SENDER),
        ("steered", May, Yes)
    );
    const INIT: Shape = event!(("model", Must, Str));
    const THINK: Shape = event!(("who", Must, Str));
    const SAY: Shape = event!(("who", Must, Str), ("text", Must, Str), ("provider", May, CLI), ("renamed", May, Str), ("relay", May, RELAY));
    const PLAN: Shape = event!(("items", Must, All(&PLAN_ITEM)));
    const HIRE: Shape =
        event!(("id", Must, Str), ("type", Must, Str), ("name", Must, Str), ("task", Must, Str), ("prompt", Must, Str), ("workflow", May, Str), ("worker", May, CLI));
    const ACT: Shape = event!(("who", Must, Str), ("id", Must, Str), ("tool", Must, Str), ("detail", Must, Str));
    const ACT_DONE: Shape = event!(("who", Must, Str), ("id", Must, Str), ("ok", Must, Bool), ("quiet", May, Yes), ("output", May, OUTPUT));
    const DIFFED: Shape = event!(("who", Must, Str), ("id", Must, Str), ("diff", Must, DIFF));
    const REPORT: Shape = event!(("who", Must, Str), ("text", Must, Str), ("provider", May, CLI));
    const LEAVE: Shape = event!(("who", Must, Str), ("ok", Must, Bool), ("tokens", Must, Num), ("tools", Must, Num), ("ms", Must, Num), ("failure", May, FAILURE));
    const ASK: Shape = ask!(("k", Must, Str), ("callId", May, Str));
    const ASK_DONE: Shape = event!(("requestId", Must, Str), ("allow", Must, Bool), ("cancelled", May, Bool), ("reason", May, Str));
    const END: Shape = event!(("ok", Must, Bool), ("text", Must, Str), ("ms", Must, Num), ("stopped", May, Bool));
    const ERROR: Shape = event!(("message", Must, Str));
    const PEER: Shape = event!(("from", Must, Str), ("text", Must, Str), ("subagent", May, Str));
    const SHELL: Shape = event!(("id", Must, Str), ("command", Must, Str));
    const SHELL_DONE: Shape = event!(("id", Must, Str), ("code", Must, Nullable(&Num)), ("output", Must, Str), ("ms", Must, Num), ("byUser", May, Yes));
    const FILES: Shape = event!(("who", Must, Str), ("caption", May, Str), ("files", Must, Each(&SENT_FILE)), ("generated", May, GENERATED), ("result", May, RESULT_CARD));
    const CHECKPOINT: Shape = event!(("n", Must, Num), ("turn", Must, Num), ("files", Must, Num), ("undo", May, Num));
    const CUT: Shape = event!(("why", Must, Word(&["rewind", "retry", "version"])), ("from", Must, Num), ("to", Must, Num), ("exchanges", May, Num), ("files", May, Num));
    const UNCUT: Shape = event!(("of", Must, Num));
    const FORKED: Shape = event!(("from", Must, Str), ("name", Must, Str));
    // `bundle` is left out: a page of a machine is the single one kept in /attachments/
    const ARTIFACT: Shape = event!(("who", Must, Str), ("title", Must, Str), ("url", Must, URL), ("stored", Or(NO_STORED), Nullable(&STORED)));
    const COMPACT: Shape = event!(("auto", Must, Bool), ("before", Must, Num), ("after", Must, Num), ("idle", May, Yes));
    const CLEARED: Shape = event!();
    const NOTE: Shape = event!(("text", Must, Str));
    const BRANCH: Shape = event!(("what", Must, Word(&["moved", "merged", "discarded", "kept", "cleaned"])), ("branch", Must, Str), ("base", Must, Str), ("behind", May, Num));
    const STATE_NEWS: Shape = event!(("state", Must, STATE), ("reason", May, Str));
    let shape = match raw.get("k")?.as_str()? {
        "start" => &START,
        "init" => &INIT,
        "think" => &THINK,
        "say" => &SAY,
        "plan" => &PLAN,
        "hire" => &HIRE,
        "act" => &ACT,
        "act_done" => &ACT_DONE,
        "diff" => &DIFFED,
        "report" => &REPORT,
        "leave" => &LEAVE,
        "ask" => &ASK,
        "ask_done" => &ASK_DONE,
        "end" => &END,
        "error" => &ERROR,
        "peer" => &PEER,
        "shell" => &SHELL,
        "shell_done" => &SHELL_DONE,
        "files" => &FILES,
        "artifact" => &ARTIFACT,
        "compact" => &COMPACT,
        "cleared" => &CLEARED,
        "note" => &NOTE,
        "branch" => &BRANCH,
        "state" => &STATE_NEWS,
        "checkpoint" => &CHECKPOINT,
        "cut" => &CUT,
        "uncut" => &UNCUT,
        "forked" => &FORKED,
        _ => return None,
    };
    reading.read(shape, raw)
}

const EVENT: Shape = Custom(event);
const LOGGED: Shape = Object(&[("seq", Must, Num), ("at", Must, Num), ("ev", Must, EVENT)]);
const STATE: Shape = Word(&["starting", "work", "perm", "wait", "done", "closed", "error"]);

const COMMAND: Shape = Object(&[("name", Must, Str), ("description", May, Str), ("argumentHint", May, Str), ("aliases", May, STRS)]);
const WINDOW: Shape = Object(&[("name", Must, Str), ("utilization", Must, Num), ("resetsAt", Must, Nullable(&Num))]);
const QUOTA: Shape = Object(&[("fiveHour", Must, Nullable(&Num)), ("resetsAt", Must, Nullable(&Num)), ("seenAt", May, Num), ("windows", Must, All(&WINDOW))]);
const OPTION_VALUE: Shape = Object(&[("id", Must, Str), ("name", Must, Str), ("description", May, Str)]);
const OPTION: Shape = Object(&[("id", Must, Str), ("name", Must, Str), ("category", May, Str), ("current", Must, Str), ("values", Must, Each(&OPTION_VALUE))]);
const WORKER_MODEL: Shape = Object(&[("id", Must, Str), ("name", Must, Str)]);
const WORKER_LIMIT: Shape = Object(&[("percent", Must, Num), ("windowMinutes", Must, Num), ("resetsAt", Must, Num)]);
const WORKER_DETAILS: Shape = Object(&[("models", Must, All(&WORKER_MODEL)), ("limits", Must, All(&WORKER_LIMIT)), ("plan", May, Str), ("options", May, AGENT_OPTIONS)]);
const SIGN_INS: Shape = Entries(&Str, &Word(&["ready", "signedOut"]));
const DETAILS_BY_CLI: Shape = Entries(&Str, &WORKER_DETAILS);
const CLAUDE: Shape = Object(&[("found", Must, Bool), ("version", May, Str)]);
const MODEL: Shape = Object(&[("value", Must, Str), ("label", Must, Str), ("description", May, Str), ("efforts", Must, Each(&EFFORT)), ("fast", May, Bool)]);

const PENDING: Shape = Object(&[("id", Must, Str), ("text", Must, Str), ("since", Must, Num)]);
const GIT: Shape = Object(&[("dirty", Must, Num), ("unpushed", Must, Num), ("noUpstream", Must, Bool), ("branch", Must, Str)]);
const PULL_REQUEST: Shape = Object(&[
    ("forge", Must, Word(&["github", "gitlab", "gitea"])),
    ("host", Must, Str),
    ("repo", Must, Str),
    ("number", Must, Num),
    ("url", Must, URL),
    ("title", Must, Str),
    ("state", Must, Word(&["open", "draft", "merged", "closed"])),
    ("base", May, Str),
    ("head", May, Str),
    ("checks", Must, Word(&["none", "pending", "success", "failure"])),
    ("review", Must, Word(&["approved", "changes_requested", "commented", "none"])),
    ("headSha", May, Str),
    ("changesAt", May, Str),
    ("conflicts", May, Bool),
    ("watched", Must, Bool),
    ("checkedAt", Must, Num),
]);
const TICKET: Shape = Object(&[("key", Must, Str), ("title", Must, Str), ("url", Must, URL)]);
const CODE_REPO: Shape = Object(&[("root", Must, Str), ("main", Must, Str), ("branch", May, Str)]);
const MANUAL: Shape = Object(&[("tags", May, Yes), ("section", May, Yes), ("added", May, STRS), ("removed", May, STRS)]);
const QUEUED_RELAY: Shape = Object(&[("from", Must, AGENT), ("since", Must, Nullable(&Num))]);
const QUEUED: Shape = Object(&[
    ("id", Must, Str),
    ("text", Must, Str),
    ("images", May, Num),
    ("files", May, Num),
    ("handoff", May, AGENT),
    ("relay", May, QUEUED_RELAY),
    ("quiet", May, Yes),
    ("sender", May, SENDER),
    ("held", May, Yes),
    ("steering", May, Yes),
]);
const SUBAGENT: Shape = Object(&[("id", Must, Str), ("name", Must, Str), ("type", Must, Str), ("task", May, Str)]);
const WORKER: Shape = Object(&[("id", Must, Str), ("name", Must, Str), ("worker", Must, CLI), ("kind", Must, Word(&["review", "task", "image"])), ("since", Must, Num)]);
const BACKGROUND: Shape = Object(&[("id", Must, Str), ("description", Must, Str), ("kind", May, Word(&["shell", "monitor"]))]);
const RESULT: Shape = Object(&[("text", Must, Str), ("turn", Must, Num)]);
const CONTEXT: Shape = Object(&[("used", Must, Num), ("max", Must, Num)]);
const CACHE_REQUEST: Shape = Object(&[
    ("at", Must, Num),
    ("model", Must, Str),
    ("fast", May, Yes),
    ("read", Must, Num),
    ("write", Must, Num),
    ("uncached", Must, Num),
    ("output", Must, Num),
    ("ttl", May, Word(&["5m", "1h"])),
    ("rebuild", May, Word(&["idle", "compact", "model", "prefix"])),
    ("rebuildUsd", May, Num),
]);
const CACHE_TOTALS: Shape = Object(&[
    ("requests", Must, Num),
    ("read", Must, Num),
    ("write", Must, Num),
    ("uncached", Must, Num),
    ("output", Must, Num),
    ("rebuilds", Must, Num),
    ("rebuildUsd", Must, Num),
]);
const CACHE: Shape = Object(&[("requests", Must, Each(&CACHE_REQUEST)), ("totals", Must, CACHE_TOTALS)]);
const REMOTE: Shape = Object(&[("url", Must, Any(&[Word(&[""]), URL])), ("state", Must, Word(&["connecting", "connected", "failed"]))]);
const PICTURE: Shape = Object(&[("name", Must, STORED), ("url", Must, Str), ("at", Must, Num)]);
const CHROME: Shape = Object(&[("url", Must, URL), ("title", Must, Str), ("at", Must, Num), ("picture", May, PICTURE)]);
const LIMIT_ORIGIN: Shape = Object(&[("agent", Must, AGENT), ("backAt", May, Num)]);
const PENDING_SWITCH: Shape = Object(&[("to", Must, AGENT), ("reason", Must, Word(&["limit", "user"]))]);
const BRANCH_STATUS: Shape = Object(&[("ahead", Must, Num), ("behind", Must, Num), ("files", Must, Num), ("dirty", Must, Num), ("head", Must, Str), ("localFiles", May, STRS)]);
const PROBLEM: Shape = Any(&[
    Object(&[("kind", Must, Word(&["dirty", "overlap"])), ("count", Must, Num)]),
    Object(&[("kind", Must, Word(&["behind", "stopped", "noCheck"]))]),
    Object(&[("kind", Must, Word(&["elsewhere"])), ("folder", Must, Str)]),
    Object(&[("kind", Must, Word(&["git"])), ("text", Must, Str)]),
    Object(&[("kind", Must, Word(&["conflict"])), ("files", Must, STRS)]),
    Object(&[("kind", Must, Word(&["red", "noStart"])), ("code", Must, Num), ("output", Must, Str)]),
    Object(&[("kind", Must, Word(&["timedOut"])), ("minutes", Must, Num), ("output", Must, Str)]),
]);
const MERGE: Shape = Any(&[
    Object(&[("step", Must, Word(&["asked"])), ("retried", Must, Bool), ("thenOff", May, Yes)]),
    Object(&[("step", Must, Word(&["failed"])), ("problem", Must, PROBLEM), ("thenOff", May, Yes), ("queued", May, Yes)]),
    Object(&[
        ("step", Must, Word(&["queued"])),
        ("stage", Must, Word(&["waiting", "preparing", "rebasing", "checking", "landing", "fixing"])),
        ("at", Must, Num),
        ("returns", May, Num),
        ("why", May, Word(&["conflict", "red"])),
    ]),
]);
const WORKTREE: Shape = Object(&[
    ("branch", Must, Str),
    ("base", Must, Str),
    ("root", Must, Str),
    ("mainRoot", Must, Str),
    ("home", Must, Str),
    ("canPr", May, Bool),
    ("canCheck", May, Bool),
    ("borrowed", May, Yes),
    ("own", May, Yes),
    ("settingUp", May, Yes),
    ("status", May, BRANCH_STATUS),
    ("merge", May, MERGE),
]);
const RESTRICT: Shape =
    Object(&[("plugins", Must, STRS), ("mcpServers", Must, STRS), ("claudeMd", Must, STRS), ("skills", Must, STRS), ("autoMemoryOff", Must, Bool), ("tools", May, STRS)]);

/// What git and GitHub say there (shared/git.ts): the links lead to the web only.
const REVIEW_POINT: Shape = Object(&[("id", Must, Str), ("path", Must, Str), ("line", Must, Nullable(&Num)), ("text", Must, Str), ("root", May, Str)]);
const GIT_FILE: Shape = Object(&[
    ("path", Must, Str),
    ("status", Must, Word(&["modified", "added", "deleted", "conflict"])),
    ("added", Must, Num),
    ("removed", Must, Num),
    ("patch", Must, Str),
    ("binary", May, Yes),
    ("truncated", May, Yes),
    ("mine", Must, Bool),
    ("by", May, Str),
]);
const GIT_COMMIT: Shape = Object(&[("sha", Must, Str), ("subject", Must, Str), ("author", Must, Str), ("at", Must, Num), ("pushed", Must, Bool)]);
const GIT_REMOTE: Shape = Object(&[("host", Must, Str), ("repo", Must, Str), ("path", May, Str), ("forge", May, Word(&["gitlab"]))]);
const PILOT_OPTIONS: Shape =
    Object(&[("review", Or(|_| Value::Bool(true)), Bool), ("checks", Must, Bool), ("comments", Must, Bool), ("conflicts", Must, Bool), ("merge", Must, Bool)]);
const PILOT_STOP: Shape = Word(&["attempts", "budget", "moved", "empty", "failed"]);
const MERGE_METHOD: Shape = Word(&["squash", "merge", "rebase"]);
const GIT_FLIGHT: Shape = Object(&[
    ("options", Must, PILOT_OPTIONS),
    ("step", May, Word(&["commit", "repair", "review", "fix", "open"])),
    ("attempts", Must, Num),
    ("costUsd", Must, Num),
    ("stopped", May, PILOT_STOP),
    ("problem", May, Str),
]);
const GIT_REPO: Shape = Object(&[
    ("root", Must, Str),
    ("name", Must, Str),
    ("branch", Must, Nullable(&Str)),
    ("base", Must, Nullable(&Str)),
    ("onBase", Must, Bool),
    ("behind", Must, Num),
    ("unpushed", Must, Num),
    ("published", Must, Bool),
    ("remote", May, GIT_REMOTE),
    ("operation", May, Word(&["merge", "rebase", "cherry-pick", "revert"])),
    ("files", Must, Each(&GIT_FILE)),
    ("more", Must, Num),
    ("commits", Must, Each(&GIT_COMMIT)),
    ("reviewed", May, Word(&["clean", "fixed", "skipped"])),
    ("options", May, PILOT_OPTIONS),
    ("flight", May, GIT_FLIGHT),
]);
const GIT_STATE: Shape =
    Object(&[("repos", Must, Each(&GIT_REPO)), ("outside", Must, STRS), ("points", Must, Each(&REVIEW_POINT)), ("reviewing", Must, Bool), ("fixing", May, Yes)]);
const GIT_RANGE: Shape = Any(&[Object(&[("kind", Must, Word(&["branch"]))]), Object(&[("kind", Must, Word(&["commit", "since"])), ("sha", Must, Str)])]);
const NO: Shape = Custom(|_, raw| (*raw == Value::Bool(false)).then(|| raw.clone()));
const GIT_OUTCOME: Shape = Any(&[
    Object(&[("ok", Must, Yes), ("undo", May, Str), ("text", May, Str), ("title", May, Str), ("url", May, URL)]),
    Object(&[("ok", Must, NO), ("why", Must, Str), ("refused", May, Word(&["commit", "push"])), ("conflict", May, STRS)]),
]);
const PR_COMMENT: Shape = Object(&[("id", Must, Num), ("author", Must, Str), ("bot", May, Yes), ("body", Must, Str), ("at", Must, Num)]);
const PR_THREAD: Shape = Object(&[
    ("id", Must, Str),
    ("path", Must, Str),
    ("line", Must, Nullable(&Num)),
    ("side", Must, Word(&["old", "new"])),
    ("resolved", Must, Bool),
    ("outdated", May, Yes),
    ("trusted", Must, Bool),
    ("url", May, URL),
    ("comments", Must, Each(&PR_COMMENT)),
]);
const PR_CHECK: Shape = Object(&[
    ("name", Must, Str),
    ("state", Must, Word(&["success", "failure", "pending", "skipped"])),
    ("url", May, URL),
    ("job", May, Str),
    ("run", May, Str),
    ("redOnBase", May, Yes),
]);
const PR_REVIEWER: Shape = Object(&[("login", Must, Str), ("state", Must, Word(&["approved", "changes_requested", "commented", "pending"]))]);
const PR_DETAIL: Shape = Object(&[
    ("url", Must, URL),
    ("number", Must, Num),
    ("host", Must, Str),
    ("repo", Must, Str),
    ("title", Must, Str),
    ("body", Must, Str),
    ("state", Must, Word(&["open", "draft", "merged", "closed"])),
    ("author", Must, Str),
    ("viewer", Must, Str),
    ("mine", Must, Bool),
    ("canWrite", Must, Bool),
    ("base", Must, Str),
    ("head", Must, Str),
    ("headSha", Must, Str),
    ("conflicts", Must, Bool),
    ("moved", May, Yes),
    ("computing", Must, Bool),
    ("held", Must, Bool),
    ("needsReview", Must, Bool),
    ("checks", Must, Each(&PR_CHECK)),
    ("threads", Must, Each(&PR_THREAD)),
    ("reviewers", Must, Each(&PR_REVIEWER)),
    ("methods", Must, Each(&MERGE_METHOD)),
    ("added", Must, Num),
    ("removed", Must, Num),
    ("files", Must, Num),
    ("root", Must, Nullable(&Str)),
    ("readAt", Must, Num),
]);
const PR_VERDICT: Shape =
    Object(&[("verdict", Must, Word(&["fix", "ask", "leave"])), ("title", May, Str), ("reason", May, Str), ("reply", May, Str), ("options", May, STRS), ("heard", Must, Num)]);
const PR_FIX: Shape = Object(&[
    ("status", Must, Word(&["working", "ready", "pushing"])),
    ("items", Must, STRS),
    ("from", Must, Str),
    ("at", Must, Num),
    ("replies", Must, Entries(&Str, &Str)),
    ("commits", May, STRS),
    ("files", May, Num),
    ("auto", May, Yes),
]);
const PR_PILOT: Shape = Object(&[
    ("mode", Must, Word(&["manual", "auto"])),
    ("options", Must, PILOT_OPTIONS),
    ("attempts", Must, Num),
    ("costUsd", Must, Num),
    ("stopped", May, PILOT_STOP),
    ("problem", May, Str),
    ("verdicts", Must, Entries(&Str, &PR_VERDICT)),
    ("choices", Must, Entries(&Str, &Str)),
    ("busy", May, Word(&["triage", "review"])),
    ("fix", May, PR_FIX),
    ("points", May, Each(&REVIEW_POINT)),
    ("heads", Must, STRS),
    ("method", May, MERGE_METHOD),
    ("toldReady", May, Str),
]);

/// team, trigger, hidden and spawnedBy are left out: they name things this computer does not have
const SESSION_FIELDS: Shape = Object(&[
    ("ref", May, Str),
    ("id", Must, Id),
    ("name", Must, Str),
    ("cwd", Must, Str),
    ("model", Must, Str),
    ("activeModel", Must, Str),
    ("forkOf", May, RAW_ID),
    ("forkAt", May, RAW_ID),
    ("checkpointFrom", May, Num),
    ("filesMovedOn", May, Yes),
    ("leftConversations", May, Each(&RAW_ID)),
    ("rewound", May, REWOUND),
    ("versions", May, VERSIONS),
    ("claudeVersion", May, Str),
    ("compacting", May, Word(&["auto", "manual"])),
    ("quietFrom", May, Num),
    ("effort", May, EFFORT),
    ("ultracode", May, Bool),
    ("fastMode", May, Bool),
    ("fastModeBlocked", May, Str),
    ("permissionMode", Must, Word(&["auto", "acceptEdits", "manual", "plan"])),
    ("introducedAs", May, Str),
    ("tags", May, STRS),
    ("suggestedTag", May, Str),
    ("title", May, Str),
    ("titleDraft", May, Yes),
    ("named", May, Yes),
    ("untrusted", May, Bool),
    ("pending", May, Each(&PENDING)),
    ("dismissedPending", May, STRS),
    ("git", May, GIT),
    ("pullRequests", May, Each(&PULL_REQUEST)),
    ("ticket", May, TICKET),
    ("repo", May, CODE_REPO),
    ("firstMessage", May, Str),
    ("manual", May, MANUAL),
    ("autoTag", May, Str),
    ("resting", May, Bool),
    ("queued", May, Each(&QUEUED)),
    ("state", Must, STATE),
    ("stateSince", Must, Num),
    ("busySince", May, Num),
    ("remoteSession", May, Str),
    ("createdAt", Must, Num),
    ("turns", Must, Num),
    ("permissions", Must, Each(&PERMISSION)),
    ("secrets", May, STRS),
    ("inheritedSecrets", May, STRS),
    ("project", May, Str),
    ("spawned", May, Yes),
    ("fromRun", May, Yes),
    ("strictModes", May, Yes),
    ("restWhenDone", May, Yes),
    ("subagents", Must, Each(&SUBAGENT)),
    ("workers", May, Each(&WORKER)),
    ("background", May, Each(&BACKGROUND)),
    ("scheduled", May, Num),
    ("pausedUntil", May, Num),
    ("pausedCrons", May, Num),
    ("command", Must, Str),
    ("lastMessage", Must, Str),
    ("lastWords", May, Str),
    ("result", May, RESULT),
    ("error", May, Str),
    ("turnFailed", May, Yes),
    ("signedOut", May, Yes),
    ("resumable", Must, Bool),
    ("lastSeq", Must, Num),
    ("seenSeq", May, Num),
    ("unread", May, Yes),
    ("conversationId", May, RAW_ID),
    ("context", May, CONTEXT),
    ("agentCostUsd", May, Num),
    ("cache", May, CACHE),
    ("remote", May, REMOTE),
    ("chrome", May, CHROME),
    ("suggestion", May, Str),
    ("accountsBrowser", May, Word(&["shared", "chrome"])),
    ("account", May, Str),
    ("provider", May, CLI),
    ("providerConversations", May, Entries(&Str, &Str)),
    ("providerSeen", May, Entries(&Str, &Num)),
    ("providerFork", May, CLI),
    ("providerModels", May, Entries(&Str, &Str)),
    ("providerOptions", May, Entries(&Str, &Entries(&OPTION_ID, &OPTION_ID))),
    ("agentOptions", May, AGENT_OPTIONS),
    ("commands", May, Each(&COMMAND)),
    ("limitOrigin", May, LIMIT_ORIGIN),
    ("agentLimits", May, Entries(&Str, &Num)),
    ("pendingHandoff", May, QUEUED_RELAY),
    ("pendingSwitch", May, PENDING_SWITCH),
    ("accountChosen", May, Yes),
    ("worktree", May, WORKTREE),
    ("checkout", May, Str),
    ("toldPlace", May, Str),
    ("toldSharedBrowser", May, Yes),
    ("toldChrome", May, Yes),
    ("toldSecrets", May, Yes),
    ("toldWorkers", May, Yes),
    ("toldMods", May, Yes),
    ("agent", May, Str),
    ("runEnd", May, Word(&["succeeded", "errored", "limited", "capped", "unfinished"])),
    ("role", May, Str),
    ("allowedTools", May, STRS),
    ("alwaysAllowed", May, STRS),
    ("steers", May, Yes),
    ("restrict", May, RESTRICT),
]);

/// a session says which machine it is of itself
fn session(reading: &mut Reading, raw: &Value) -> Option<Value> {
    let mut found = reading.read(&SESSION_FIELDS, raw)?;
    found["machine"] = reading.machine.into();
    Some(found)
}

const SESSION: Shape = Custom(session);

const MCP_SERVER: Shape = Object(&[
    ("name", Must, Str),
    ("state", Must, Word(&["connected", "pending", "failed", "needs-auth", "disabled"])),
    ("source", Must, Word(&["user", "project", "local", "plugin", "claudeai", "other"])),
    ("transport", Must, Str),
    ("tools", Must, Num),
    ("error", May, Str),
]);
const SHARE: Shape = Object(&[("name", Must, Str), ("percent", Must, Num)]);
const MEMORY_FILE: Shape = Object(&[("path", Must, Str), ("kind", Must, Str), ("tokens", Must, Num)]);
const CATEGORY: Shape = Object(&[("name", Must, Str), ("tokens", Must, Num), ("kind", Must, Word(&["used", "deferred", "buffer", "free"]))]);
const USAGE: Shape = Object(&[
    ("model", Must, Str),
    ("used", Must, Num),
    ("max", Must, Num),
    ("autoCompactAt", Must, Nullable(&Num)),
    ("memoryFiles", Must, All(&MEMORY_FILE)),
    ("categories", Must, All(&CATEGORY)),
]);
const USAGE_LIMIT: Shape =
    Object(&[("kind", Must, Word(&["session", "weekly", "weeklyModel", "other"])), ("model", May, Str), ("percent", Must, Num), ("resetsAt", Must, Nullable(&Num))]);
const SPENT: Shape = Object(&[("costUsd", Must, Num), ("durationMs", Must, Num), ("apiMs", Must, Num), ("linesAdded", Must, Num), ("linesRemoved", Must, Num)]);
const WEEK: Shape = Object(&[("requests", Must, Num), ("sessions", Must, Num), ("skills", Must, All(&SHARE)), ("agents", Must, All(&SHARE)), ("mcpServers", Must, All(&SHARE))]);
const REPORT: Shape = Object(&[("plan", Must, Str), ("limits", Must, All(&USAGE_LIMIT)), ("session", Must, SPENT), ("week", Must, Nullable(&WEEK))]);
const INSPECTION: Shape = Any(&[
    Object(&[("view", Must, Word(&["mcp"])), ("servers", Must, All(&MCP_SERVER))]),
    Object(&[("view", Must, Word(&["context"])), ("usage", Must, USAGE)]),
    Object(&[("view", Must, Word(&["usage"])), ("report", Must, REPORT)]),
]);

const START_WORKTREE: Shape = Object(&[("folder", Must, Str), ("branch", Must, Str)]);
const START_ITEM: Shape = Object(&[("number", Must, Num), ("title", Must, Str), ("url", Must, URL), ("author", Must, Str)]);
const START_POINTS: Shape = Object(&[
    ("worktrees", Must, Each(&START_WORKTREE)),
    ("remote", Must, STRS),
    ("pulls", Must, Each(&START_ITEM)),
    ("issues", Must, Each(&START_ITEM)),
    ("repo", May, Str),
    ("why", May, Str),
]);
const PROJECT_DEFAULTS: Shape =
    Object(&[("provider", May, AGENT), ("model", May, Str), ("permissionMode", May, Word(&["manual", "acceptEdits", "auto", "plan"])), ("isolate", May, Bool)]);
const FOLDER_REPO: Shape = Object(&[
    ("root", Must, Str),
    ("sub", Must, Str),
    ("branch", Must, Str),
    ("branches", Must, STRS),
    ("dirty", Must, Num),
    ("merged", Must, Num),
    ("project", May, PROJECT_DEFAULTS),
]);
const BRANCH_ROW: Shape = Object(&[
    ("branch", Must, Str),
    ("folder", Must, Nullable(&Str)),
    ("base", Must, Str),
    ("name", May, Str),
    ("conversation", May, Str),
    ("at", Must, Num),
    ("head", Must, Str),
    ("ahead", Must, Num),
    ("dirty", Must, Num),
    ("localFiles", May, STRS),
    ("unread", May, Yes),
    ("merged", Must, Bool),
    ("claude", Must, Bool),
    ("inUse", May, Yes),
]);
const TEXT_MATCH: Shape = Object(&[("text", Must, Str), ("start", Must, Num), ("length", Must, Num)]);
const CONVERSATION: Shape = Object(&[
    ("id", Must, RAW_ID),
    ("title", Must, Str),
    ("preview", Must, Str),
    ("updatedAt", Must, Num),
    ("name", May, Str),
    ("tags", May, STRS),
    ("archived", May, Bool),
    ("match", May, TEXT_MATCH),
    ("cwd", May, Str),
    ("provider", May, CLI),
]);
const CHANGE: Shape = Object(&[
    ("path", Must, Str),
    ("status", Must, Word(&["modified", "added", "deleted", "outside"])),
    ("added", Must, Num),
    ("removed", Must, Num),
    ("patch", Must, Str),
    ("binary", May, Yes),
    ("truncated", May, Yes),
]);
const CHANGES: Shape = Object(&[("files", Must, Each(&CHANGE)), ("added", Must, Num), ("removed", Must, Num), ("touched", Must, Num)]);
const EXCHANGE: Shape = Object(&[("question", Must, Str), ("answer", Must, Str)]);
const ASIDE: Shape = Object(&[("question", Must, Str), ("answer", Must, Str), ("state", Must, Word(&["asking", "answered", "failed"])), ("earlier", May, All(&EXCHANGE))]);
const LIMIT_QUESTION: Shape = Object(&[
    ("id", Must, Id),
    ("account", Must, Str),
    ("direction", Must, Word(&["away", "back"])),
    ("resetsAt", Must, Nullable(&Num)),
    ("sessions", Must, Each(&Id)),
    ("answer", May, Check(is_limit_choice)),
    ("agent", May, CLI),
]);

const ENTRY: Shape = Object(&[("name", Must, Str), ("folder", Must, Bool)]);
const SESSION_FILE: Shape = Object(&[
    ("path", Must, Str),
    ("text", Must, Nullable(&Str)),
    ("unreadable", May, Word(&["binary", "tooBig", "missing"])),
    ("notUtf8", May, Yes),
    ("version", Must, Str),
    ("size", May, Num),
]);
const TAB: Shape = Object(&[("id", Must, Str), ("url", Must, Str), ("title", Must, Str)]);
const SIZE: Shape = Object(&[("width", Must, Num), ("height", Must, Num)]);
const POINTER: Shape = Object(&[("x", Must, Num), ("y", Must, Num), ("clicks", Must, Num)]);
const BROWSER: Shape = Object(&[
    ("tabs", Must, All(&TAB)),
    ("active", Must, Nullable(&Str)),
    ("format", Must, Word(&["desktop", "mobile"])),
    ("size", Must, Nullable(&SIZE)),
    ("pointer", Must, Nullable(&POINTER)),
    ("typing", Must, Bool),
    ("password", May, Bool),
    ("typingChecks", May, Num),
]);
const TERMINAL_TAB: Shape =
    Object(&[("id", Must, Id), ("sessionId", Must, Id), ("title", Must, Str), ("exitCode", May, Num), ("shell", May, Word(&["cmd", "powershell", "posix"])), ("run", May, Str)]);
const TEXT_PLACE: Shape = Object(&[("path", Must, Str), ("line", Must, Num), ("text", Must, Str), ("start", Must, Num), ("length", Must, Num)]);
const ELEMENT_BOX: Shape = Object(&[("x", Must, Num), ("y", Must, Num), ("width", Must, Num), ("height", Must, Num)]);
const PAGE_ELEMENT: Shape = Object(&[("label", Must, Str), ("box", Must, ELEMENT_BOX), ("text", May, Str), ("picture", May, Str)]);
const DEV_SERVER: Shape = Object(&[("sessionId", Must, Id), ("port", Must, Num), ("name", Must, Str), ("taskId", May, Str)]);
const PROJECT_COMMAND: Shape = Object(&[("name", Must, Str), ("command", Must, Str)]);
const PATH_ENTRY: Shape = Object(&[("path", Must, Str), ("folder", Must, Bool)]);
const CODE: Shape = Object(&[("hooks", Must, STRS), ("mcpServers", Must, STRS), ("settings", Must, STRS), ("instructions", Must, Bool)]);
const CLAUDE_DEFAULTS: Shape = Object(&[("current", Must, Custom(claude_settings)), ("outputStyles", Must, STRS)]);
const SCOPE: Shape = Object(&[("messages", Must, STRS), ("preferences", Must, STRS), ("full", May, Yes)]);
const DEVICE: Shape = Object(&[("scope", Must, SCOPE)]);

/// One odd part must not cost the whole snapshot: the machine would show nothing.
const HELLO: Shape = Object(&[
    ("sessions", Must, Each(&SESSION)),
    ("models", Must, Each(&MODEL)),
    ("commands", Must, Each(&COMMAND)),
    ("folderCommands", Must, Entries(&Str, &Each(&COMMAND))),
    ("roots", Or(|_| json!([])), STRS),
    ("quota", Or(|_| Value::Null), Nullable(&QUOTA)),
    ("claude", Or(|_| json!({ "found": false })), CLAUDE),
    ("preferences", Or(|reading| whole_preferences(&json!({}), reading.home)), Custom(preferences)),
    ("workerStatus", May, SIGN_INS),
    ("workerDetails", May, DETAILS_BY_CLI),
    ("needsNode", May, STRS),
    ("browserAvailable", Or(|_| Value::Bool(false)), Bool),
    ("browsers", Must, Entries(&Custom(browser_id), &BROWSER)),
    ("device", Must, DEVICE),
]);

/// The shape of a type of message, and whether it is about no id of the machine, so says which machine it is; None for a
/// type not listed. `hello` is not one of them: it becomes the machine's snapshot.
pub fn message(kind: &str) -> Option<(&'static Shape, bool)> {
    macro_rules! of {
        ($($field:expr),*) => {{
            const SHAPE: Shape = Object(&[$($field),*]);
            &SHAPE
        }};
    }
    const BY_SESSION: Field = ("sessionId", Must, Id);
    let by_id = |shape| Some((shape, false));
    let here = |shape| Some((shape, true));
    match kind {
        "session" => by_id(of!(("session", Must, SESSION))),
        "forgotten" => by_id(of!(BY_SESSION)),
        "ev" => by_id(of!(BY_SESSION, ("seq", Must, Num), ("at", Must, Num), ("ev", Must, EVENT))),
        "aside" => by_id(of!(BY_SESSION, ("aside", Must, Nullable(&ASIDE)))),
        "partial" => by_id(of!(BY_SESSION, ("who", Must, Str), ("text", Must, Str))),
        "log" => by_id(of!(BY_SESSION, ("events", Must, Each(&LOGGED)), ("truncated", Must, Bool), ("before", May, Num))),
        "changes" => by_id(of!(BY_SESSION, ("changes", Must, CHANGES))),
        "rewindPreview" => by_id(of!(BY_SESSION, ("before", Must, Num), ("exchanges", Must, Num), ("files", Must, Nullable(&STRS)), ("why", May, Str))),
        "git" => by_id(of!(BY_SESSION, ("state", Must, GIT_STATE))),
        "gitStale" => by_id(of!(BY_SESSION)),
        "gitFiles" => by_id(of!(BY_SESSION, ("root", Must, Str), ("range", Must, GIT_RANGE), ("files", Must, Each(&GIT_FILE)))),
        // the page's own request id, given back as it was
        "gitDone" => here(of!(("id", Must, Str), ("outcome", Must, GIT_OUTCOME))),
        "pr" => by_id(of!(BY_SESSION, ("url", Must, URL), ("detail", May, PR_DETAIL), ("pilot", Must, PR_PILOT), ("error", May, Str))),
        "prFiles" => by_id(of!(BY_SESSION, ("url", Must, URL), ("files", Must, Each(&GIT_FILE)), ("error", May, Str))),
        "folder" => by_id(of!(BY_SESSION, ("folder", Must, Str), ("entries", Must, Nullable(&Each(&ENTRY))))),
        "textFound" => by_id(of!(BY_SESSION, ("id", Must, Num), ("query", Must, Str), ("matches", Must, Each(&TEXT_PLACE)), ("more", Must, Bool))),
        "file" => by_id(of!(BY_SESSION, ("outcome", Must, Word(&["read", "saved", "conflict"])), ("file", Must, SESSION_FILE))),
        "inspection" => by_id(of!(BY_SESSION, ("inspection", Must, INSPECTION))),
        "browser" => by_id(of!(BY_SESSION, ("lane", Must, Custom(lane)), ("browser", Must, Nullable(&BROWSER)))),
        "terminalOutput" => by_id(of!(("terminalId", Must, Id), ("data", Must, Str), ("replay", May, Bool))),
        "pointedElement" => by_id(of!(BY_SESSION, ("lane", Must, Custom(lane)), ("pick", Must, Bool), ("element", Must, Nullable(&PAGE_ELEMENT)))),
        "projectCommands" => by_id(of!(BY_SESSION, ("commands", Must, Each(&PROJECT_COMMAND)))),
        "devServers" => here(of!(("servers", Must, Each(&DEV_SERVER)))),
        "terminalTabs" => here(of!(("available", Must, Bool), ("tabs", Must, Each(&TERMINAL_TAB)))),
        // the page's own request id, given back as it was
        "terminalOpened" => here(of!(("requestId", Must, Str), ("terminalId", May, Id), ("error", May, Str))),
        "limitQuestions" => here(of!(("questions", Must, Each(&LIMIT_QUESTION)))),
        "commands" => here(of!(("commands", Must, Each(&COMMAND)))),
        "folderCommands" => here(of!(("cwd", Must, Str), ("commands", Must, Each(&COMMAND)))),
        "models" => here(of!(("models", Must, Each(&MODEL)))),
        "directories" => here(of!(("directories", Must, STRS))),
        "folderInfo" => here(of!(("cwd", Must, Str), ("repo", Must, Nullable(&FOLDER_REPO)))),
        "startPoints" => here(of!(("cwd", Must, Str), ("points", Must, START_POINTS))),
        "trustNeeded" => here(of!(("cwd", Must, Str), ("code", Must, CODE))),
        "conversations" => here(of!(("cwd", Must, Str), ("query", May, Str), ("everywhere", May, Yes), ("conversations", Must, Each(&CONVERSATION)))),
        "branches" => here(of!(("cwd", Must, Str), ("root", Must, Str), ("branches", Must, Each(&BRANCH_ROW)), ("failed", May, STRS))),
        "paths" => here(of!(("id", Must, Num), ("query", Must, Str), ("paths", Must, Each(&PATH_ENTRY)))),
        "quota" => here(of!(("quota", Must, QUOTA))),
        "workerStatus" => here(of!(("workers", Must, SIGN_INS), ("details", May, DETAILS_BY_CLI), ("catalogFound", May, STRS), ("needsNode", May, STRS))),
        "claude" => here(of!(("claude", Must, CLAUDE))),
        "preferences" => here(of!(("preferences", Must, Custom(preferences)), ("roots", Must, STRS), ("onboarded", Must, Bool), ("claudeDefaults", Must, CLAUDE_DEFAULTS))),
        "toast" => here(of!(("kind", Must, Word(&["info", "error"])), ("text", Must, Str), ("ref", May, Str))),
        _ => None,
    }
}

/// The shape of `hello`.
pub const fn hello() -> &'static Shape {
    &HELLO
}
