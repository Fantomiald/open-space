//! The tools Snowkite is signed in to (server/connections.ts), for every agent: it signs in once (sign_in.rs), keeps the
//! tokens, renews them, and hands the sessions an address of its own that reaches the tool (relay.rs). No agent ever
//! gets a token. A tool can have several connections (two companies' Jira).
//! The tokens are on a key shelf (the vault, else a file); what is not secret is in OFFICE_DIR/connections.json. The page
//! only gets names, labels and states. Nothing polls: a state is read when the page asks, and when a session uses it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared, join_all};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};
use shared::accounts::mods::{is_command_account, is_mod_id};
use shared::accounts::tools::{clean_label, is_connection_id, is_server_name, server_url};
use shared::types::{ConnectedTool, ConnectionProblem, ConnectionWaiting, ConnectionWay, Record, Secret, SecretEntry, ToolConnection, ToolStatus};
use tokio::sync::{Notify, oneshot};
use tokio::task::spawn_local;
use tokio::time::timeout;

use super::catalog::{TOOLS, catalog_tool, known_logo};
use super::http::Web;
use super::sign_in::{self, ClientAuth, Endpoint, Greeting, SignInClient, SignInError, SignInRequest, Tokens};
use crate::base::json::{self, Json, as_array, as_json, as_string};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::i18n::st;
use crate::keys::vault::KeyShelf;

/// A sign-in left open in the browser stops waiting after this.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// A state read this recently is not read again when the page opens, in ms.
const FRESH_MS: i64 = 60_000;
/// A token is renewed this long before it ends, in ms.
const RENEW_BEFORE_MS: i64 = 60_000;
const MAX_CONNECTIONS: usize = 60;
/// The tool GitHub's connection (`gh`) is one of.
/// The names of a connection's secrets on the shelf.
const ACCESS: &str = "ACCESS_TOKEN";
const REFRESH: &str = "REFRESH_TOKEN";
const CLIENT: &str = "CLIENT_SECRET";
/// The headers of a server with a key, and the variables of one run by a command: a JSON object, kept whole.
const GIVEN: &str = "GIVEN";

/// What a connection needs to be used and renewed, but its secrets.
#[derive(Clone)]
struct Access {
    client_id: String,
    auth: ClientAuth,
    /// the token endpoint
    token: String,
    revoke: Option<String>,
    resource: String,
    expires_at: Option<i64>,
}

/// How a connection is made.
#[derive(Debug, Clone, PartialEq)]
enum Way {
    /// signed in to in the browser, or open to anyone
    SignIn,
    /// headers of the user's
    Key,
    /// a program of this computer
    Command { program: String, args: Vec<String> },
}

#[derive(Clone)]
struct Stored {
    id: String,
    name: String,
    tool: Option<String>,
    url: String,
    label: String,
    /// None: not signed in, or a server that asks for no sign-in (`open`)
    access: Option<Access>,
    open: bool,
    way: Way,
    /// taken from the settings of an agent, which keeps its own
    imported: bool,
}

fn stored_way(raw: &Value) -> Way {
    match raw["command"]["program"].as_str().filter(|program| !program.is_empty()) {
        Some(program) => {
            let args = as_array(&raw["command"]["args"]).iter().filter_map(Value::as_str).map(str::to_owned).collect();
            Way::Command { program: program.to_owned(), args }
        }
        None if raw["key"] == true => Way::Key,
        None => Way::SignIn,
    }
}

fn stored_access(raw: &Value) -> Option<Access> {
    let client = as_json(&raw["client"]);
    let text = |value: &Value| Some(as_string(value, "").to_owned()).filter(|text| !text.is_empty());
    Some(Access {
        client_id: text(client.get("id")?)?,
        auth: ClientAuth::of(client.get("auth")?.as_str()?)?,
        token: text(&raw["token"])?,
        revoke: text(&raw["revoke"]),
        resource: text(&raw["resource"])?,
        expires_at: raw["expiresAt"].as_f64().filter(|at| *at != 0.0).map(|at| at as i64),
    })
}

fn stored_connection(raw: &Value) -> Option<Stored> {
    let id = raw["id"].as_str().filter(|id| is_connection_id(id))?.to_owned();
    let name = raw["name"].as_str().filter(|name| is_server_name(name))?.to_owned();
    let way = stored_way(raw);
    let url = if matches!(way, Way::Command { .. }) { String::new() } else { server_url(&raw["url"])? };
    let tool = TOOLS.iter().find(|tool| raw["tool"] == tool.id).map(|tool| tool.id.to_owned());
    let access = raw["access"].is_object().then(|| stored_access(&raw["access"])).flatten();
    Some(Stored { id, name, tool, url, label: clean_label(as_string(&raw["label"], "")), access, open: raw["open"] == true, way, imported: raw["imported"] == true })
}

fn written(each: &Stored) -> Value {
    let access = each.access.as_ref().map(|access| {
        let mut written = json!({ "client": { "id": access.client_id, "auth": access.auth.word() }, "token": access.token, "revoke": access.revoke, "resource": access.resource });
        if let Some(at) = access.expires_at {
            written["expiresAt"] = at.into();
        }
        written
    });
    let mut written = json!({ "id": each.id, "name": each.name, "tool": each.tool, "url": each.url, "label": each.label, "access": access });
    if each.open {
        written["open"] = true.into();
    }
    if each.imported {
        written["imported"] = true.into();
    }
    match &each.way {
        Way::SignIn => {}
        Way::Key => written["key"] = true.into(),
        Way::Command { program, args } => written["command"] = json!({ "program": program, "args": args }),
    }
    written
}

/// A connection gone: `last` of its tool, or the `first`, which those who chose none were using.
#[derive(Debug, Clone, PartialEq)]
pub struct Gone {
    pub connection: String,
    pub name: String,
    pub last: bool,
    pub first: bool,
}

/// Gives a name to the account a connection signed in to ("" when the tool says none), from its id and tool.
pub type NameFor = Box<dyn Fn(String, Option<String>) -> LocalBoxFuture<'static, String>>;

pub struct ConnectionsDeps {
    pub file: PathBuf,
    /// the tokens, by connection id
    pub keys: Rc<dyn KeyShelf>,
    /// where the browser comes back: Snowkite's own address
    pub redirect: String,
    pub open_browser: Box<dyn Fn(&str)>,
    pub changed: Box<dyn Fn()>,
    pub removed: Box<dyn Fn(&Gone)>,
    /// a name another server of the sessions has
    pub taken: Box<dyn Fn(&str) -> bool>,
    pub log: Box<dyn Fn(&str)>,
    pub name_for: Option<NameFor>,
    pub web: Rc<Web>,
    /// epoch ms
    pub now: Box<dyn Fn() -> i64>,
}

#[derive(Clone)]
struct Known {
    status: ToolStatus,
    problem: Option<ConnectionProblem>,
    place: Option<String>,
    at: i64,
}

fn state(status: ToolStatus) -> Known {
    Known { status, problem: None, place: None, at: 0 }
}

/// A sign-in under way.
#[derive(Default)]
struct Waiting {
    stop: Rc<Notify>,
    /// the link and the state of the request the browser was opened with
    request: Option<(String, String, String)>,
    back: Option<oneshot::Sender<Option<String>>>,
}

/// What the browser brought back (GET /relay/callback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInAnswer {
    Done,
    Refused,
    /// none we wait for
    Unknown,
}

/// What to sign in to: a tool of the catalogue, or a server of the user's.
pub enum Ask<'a> {
    Tool(&'a str),
    Server { name: &'a str, url: &'a str },
}

/// The program of a connection, its arguments, its variables.
pub type OwnCommand = (String, Vec<String>, Vec<(String, Secret)>);

/// A server the user gives with what opens it.
pub enum Given<'a> {
    /// its address
    Remote(&'a str),
    /// its program and its arguments
    Command(&'a str, &'a [String]),
}

type Renewal = Shared<LocalBoxFuture<'static, Option<Secret>>>;
type Signing = Shared<LocalBoxFuture<'static, ()>>;

#[derive(Default)]
struct State {
    list: Vec<Stored>,
    /// the connection each mod uses, by mod id: here rather than in the mod's folder, which its agent writes
    mods: Record<String>,
    known: HashMap<String, Known>,
    waiting: HashMap<String, Waiting>,
    /// the servers that let anyone say hello but want a sign-in to be used, with how they asked for it
    asking: HashMap<String, String>,
    renewing: HashMap<String, Renewal>,
    /// the sign-ins under way that add() or connect() started
    signing_in: HashMap<String, Signing>,
    named: HashSet<String>,
}

pub struct Connections {
    this: Weak<Connections>,
    deps: ConnectionsDeps,
    state: RefCell<State>,
    stopped: Cell<bool>,
}

fn new_id() -> String {
    let mut bytes = [0u8; 8];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Connections {
    pub fn new(deps: ConnectionsDeps) -> Rc<Self> {
        let shaped = |raw: &Value| raw.get("connections").is_some_and(Value::is_array);
        let raw = read_stored_json(&deps.file, shaped, |message| (deps.log)(message)).unwrap_or_default();
        let mut list: Vec<Stored> = Vec::new();
        for each in as_array(&raw["connections"]).iter().filter_map(stored_connection) {
            if list.len() < MAX_CONNECTIONS && !list.iter().any(|other| other.id == each.id) {
                list.push(each);
            }
        }
        let mods = as_json(&raw["mods"])
            .iter()
            .filter_map(|(mod_, id)| Some((mod_, id.as_str()?)))
            .filter(|(mod_, id)| is_mod_id(mod_) && (is_command_account(id) || list.iter().any(|each| each.id == *id)))
            .map(|(mod_, id)| (mod_.clone(), id.to_owned()))
            .collect();
        let state = State { list, mods, ..State::default() };
        Rc::new_cyclic(|this| Self { this: this.clone(), deps, state: RefCell::new(state), stopped: Cell::default() })
    }

    pub(super) fn web(&self) -> Rc<Web> {
        self.deps.web.clone()
    }

    fn rc(&self) -> Rc<Self> {
        self.this.upgrade().expect("a method of one still held")
    }

    pub fn tools(&self) -> Vec<ConnectedTool> {
        let list = self.state.borrow().list.clone();
        let mut tools: Vec<ConnectedTool> = Vec::new();
        for each in &list {
            let connection = self.shown(each);
            match tools.iter_mut().find(|tool| tool.name == each.name) {
                Some(tool) => tool.connections.push(connection),
                None => {
                    let logo = each.tool.is_none().then(|| known_logo(&each.name, Some(&each.url))).flatten().map(str::to_owned);
                    tools.push(ConnectedTool { name: each.name.clone(), tool: each.tool.clone(), logo, connections: vec![connection] });
                }
            }
        }
        tools
    }

    fn find(&self, id: &str) -> Option<Stored> {
        self.state.borrow().list.iter().find(|each| each.id == id).cloned()
    }

    pub fn has(&self, id: &str) -> bool {
        self.state.borrow().list.iter().any(|each| each.id == id)
    }

    pub fn name_of(&self, id: &str) -> Option<String> {
        self.find(id).map(|each| each.name)
    }

    pub fn url_of(&self, id: &str) -> Option<String> {
        self.find(id).map(|each| each.url).filter(|url| !url.is_empty())
    }

    pub fn imported(&self, name: &str) -> bool {
        self.state.borrow().list.iter().any(|each| each.name == name && each.imported)
    }

    /// What runs the server of a connection: its program, its arguments and its variables; None when no program does.
    pub fn command_of(&self, id: &str) -> Option<OwnCommand> {
        let Way::Command { program, args } = self.find(id)?.way else { return None };
        Some((program, args, self.given(id)))
    }

    /// The commands not started since Snowkite was: how they stand is not known.
    pub fn unheard_commands(&self) -> Vec<String> {
        let state = self.state.borrow();
        let unheard = state.list.iter().filter(|each| matches!(each.way, Way::Command { .. }) && !state.known.contains_key(&each.id));
        unheard.map(|each| each.id.clone()).collect()
    }

    /// The headers a request to a connection carries, with what opens it now ([`Self::token_of`]).
    pub fn headers_of(&self, id: &str, token: Option<&Secret>) -> Vec<(String, String)> {
        let Some(token) = token else { return Vec::new() };
        if self.find(id).is_some_and(|each| each.way == Way::Key) {
            return self.given(id).into_iter().map(|(name, value)| (name.to_lowercase(), value.expose().to_owned())).collect();
        }
        vec![("authorization".to_owned(), format!("Bearer {}", token.expose()))]
    }

    fn given(&self, id: &str) -> Vec<(String, Secret)> {
        let kept = self.deps.keys.entries(id).into_iter().find(|entry| entry.name == GIVEN);
        let given = kept.and_then(|entry| json::parse(entry.value.expose())).unwrap_or_default();
        as_json(&given).iter().filter_map(|(name, value)| Some((name.clone(), Secret::from(value.as_str()?.to_owned())))).collect()
    }

    pub fn used_by_mod(&self, mod_: &str) -> Option<String> {
        self.state.borrow().mods.get(mod_).cloned()
    }

    /// The user gives a mod a connection to `tool`; nothing changes when it is one to something else.
    pub fn give_mod(&self, mod_: &str, tool: &str, id: &str) {
        let of = if is_command_account(id) { Some(id.to_owned()) } else { self.name_of(id) };
        if of.as_deref() != Some(tool) {
            return;
        }
        self.state.borrow_mut().mods.insert(mod_.to_owned(), id.to_owned());
        self.save();
    }

    pub fn take_from_mod(&self, mod_: &str) {
        let taken = self.state.borrow_mut().mods.remove(mod_);
        if taken.is_some() {
            self.save();
        }
    }

    /// The mods that are gone lose theirs: another could take their name.
    pub fn keep_mods(&self, ids: &[String]) {
        let gone: Vec<String> = self.state.borrow().mods.iter().map(|(mod_, _)| mod_.to_owned()).filter(|mod_| !ids.contains(mod_)).collect();
        for mod_ in gone {
            self.take_from_mod(&mod_);
        }
    }

    /// The one signed in connection to `tool` none of `mods` uses, with its label; None when there are several to choose
    /// from, or none.
    pub fn only_free(&self, tool: &str, mods: &[String]) -> Option<(String, String)> {
        let used: Vec<String> = mods.iter().filter_map(|mod_| self.used_by_mod(mod_)).collect();
        let list = self.state.borrow().list.clone();
        let mut free = list.iter().filter(|each| each.name == tool && self.signed(each) && !used.contains(&each.id));
        let only = free.next()?;
        free.next().is_none().then(|| (only.id.clone(), only.label.clone()))
    }

    fn shown(&self, each: &Stored) -> ToolConnection {
        let signed = self.signed(each);
        let state = self.state.borrow();
        let (known, waiting) = (state.known.get(&each.id), state.waiting.get(&each.id));
        let problem = known.filter(|_| waiting.is_none()).and_then(|known| known.problem.clone().map(|problem| (problem, known.place.clone())));
        ToolConnection {
            id: each.id.clone(),
            label: each.label.clone(),
            status: known.map_or(if signed { ToolStatus::Checking } else { ToolStatus::SignedOut }, |known| known.status.clone()),
            problem: problem.as_ref().map(|(problem, _)| problem.clone()),
            place: problem.and_then(|(_, place)| place),
            way: match each.way {
                Way::SignIn => None,
                Way::Key => Some(ConnectionWay::Key),
                Way::Command { .. } => Some(ConnectionWay::Command),
            },
            waiting: waiting.map(|waiting| ConnectionWaiting { link: waiting.request.as_ref().map(|(link, _, _)| Secret::from(link.clone())) }),
        }
    }

    /// Reads how each connection stands, but those read just before (unless `again`).
    pub async fn refresh(&self, again: bool) {
        let now = (self.deps.now)();
        let due: Vec<Stored> = {
            let list = self.state.borrow().list.clone();
            let state = self.state.borrow();
            let fresh = |id: &str| state.known.get(id).is_some_and(|known| now - known.at < FRESH_MS);
            list.into_iter().filter(|each| !state.waiting.contains_key(&each.id) && (again || !fresh(&each.id))).collect()
        };
        // a program is not run to be looked at: how it stands is what its last start said
        let due: Vec<Stored> = due.into_iter().filter(|each| !matches!(each.way, Way::Command { .. }) && self.signed(each)).collect();
        join_all(due.iter().map(|each| self.check(each))).await;
    }

    /// Signs in to a tool: a new connection, whatever it already has. Err: why it cannot be.
    pub fn add(&self, asked: Ask<'_>) -> Result<String, String> {
        self.add_as(asked, false)
    }

    /// `imported`: it takes the place of the same one in an agent's settings.
    pub fn add_as(&self, asked: Ask<'_>, imported: bool) -> Result<String, String> {
        let words = &st().tools;
        let tool = match asked {
            Ask::Tool(id) => catalog_tool(id),
            Ask::Server { .. } => None,
        };
        let (name, url) = match asked {
            Ask::Server { name, url } => (name, url),
            Ask::Tool(_) => match tool.filter(|tool| !tool.claude_only).and_then(|tool| Some((tool.id, tool.url?))) {
                Some(given) => given,
                None => return Err(words.unknown.to_owned()),
            },
        };
        let there = {
            let state = self.state.borrow();
            if state.list.len() >= MAX_CONNECTIONS {
                return Err(words.too_many.to_owned());
            }
            state.list.iter().find(|each| each.name == name).map(|each| each.tool.clone())
        };
        let taken = match tool {
            // the user's own server took the tool's name
            Some(tool) => there.is_some_and(|there| there.as_deref() != Some(tool.id)),
            None => there.is_some() || (!imported && (self.deps.taken)(name)),
        };
        if taken {
            return Err((words.taken)(name));
        }
        let id = new_id();
        let connection = Stored {
            id: id.clone(),
            name: name.to_owned(),
            tool: tool.map(|tool| tool.id.to_owned()),
            url: url.to_owned(),
            label: String::new(),
            access: None,
            open: false,
            way: Way::SignIn,
            imported,
        };
        self.state.borrow_mut().list.push(connection);
        self.save();
        self.start_sign_in(&id);
        Ok(id)
    }

    /// A server with what opens it: `url` and the headers `given`, or the program run with them as its variables. `imported`:
    /// it takes the place of the same one in an agent's settings. Err: why it cannot be.
    pub fn add_given(&self, name: &str, server: Given<'_>, given: &[(String, Secret)], imported: bool) -> Result<String, String> {
        let words = &st().tools;
        {
            let state = self.state.borrow();
            if state.list.len() >= MAX_CONNECTIONS {
                return Err(words.too_many.to_owned());
            }
            if state.list.iter().any(|each| each.name == name) || (!imported && (self.deps.taken)(name)) {
                return Err((words.taken)(name));
            }
        }
        let (url, way) = match server {
            Given::Remote(url) => (url.to_owned(), Way::Key),
            Given::Command(program, args) => (String::new(), Way::Command { program: program.to_owned(), args: args.to_vec() }),
        };
        let id = new_id();
        if !given.is_empty() {
            let whole: Json = given.iter().map(|(name, value)| (name.clone(), value.expose().into())).collect();
            let entry = SecretEntry { name: GIVEN.to_owned(), value: Secret::from(json::stringify(&whole)), scope: None };
            let kept = self.deps.keys.set(&id, &[entry]).map_err(|error| error.to_string())?;
            if kept.is_empty() {
                return Err((st().devices.key_not_kept)(name));
            }
        }
        let connection = Stored { id: id.clone(), name: name.to_owned(), tool: None, url, label: String::new(), access: None, open: false, way, imported };
        self.state.borrow_mut().list.push(connection.clone());
        self.save();
        if connection.way == Way::Key {
            let connections = self.rc();
            spawn_local(async move { connections.check(&connection).await });
        }
        (self.deps.changed)();
        Ok(id)
    }

    /// Whether the program of a connection answered when it was last started.
    pub fn heard(&self, id: &str, answered: bool) {
        if let Some(each) = self.find(id) {
            self.know(&each, state(if answered { ToolStatus::Connected } else { ToolStatus::Failed }));
        }
    }

    fn start_sign_in(&self, id: &str) {
        let (connections, asked) = (self.rc(), id.to_owned());
        let task = spawn_local(async move {
            connections.login(&asked).await;
            connections.state.borrow_mut().signing_in.remove(&asked);
        });
        let signing = task.map(|_| ()).boxed_local().shared();
        self.state.borrow_mut().signing_in.insert(id.to_owned(), signing);
    }

    /// Has the user sign in to a tool: again to the connection it has, else to a new one.
    pub fn connect(&self, tool: &str) -> Result<String, String> {
        let list = self.state.borrow().list.clone();
        let Some(there) = list.iter().find(|each| each.tool.as_deref() == Some(tool) && !self.signed(each)) else { return self.add(Ask::Tool(tool)) };
        if !self.state.borrow().signing_in.contains_key(&there.id) {
            self.start_sign_in(&there.id);
        }
        Ok(there.id.clone())
    }

    /// Whether the tool has a connection signed in.
    pub fn connected(&self, tool: &str) -> bool {
        let list = self.state.borrow().list.clone();
        list.iter().any(|each| each.tool.as_deref() == Some(tool) && self.signed(each))
    }

    /// Once the sign-in connect() started is over: whether the user is signed in.
    pub async fn signed_in(&self, id: &str) -> bool {
        let signing = self.state.borrow().signing_in.get(id).cloned();
        if let Some(signing) = signing {
            signing.await;
        }
        self.find(id).is_some_and(|each| self.signed(&each))
    }

    pub fn name(&self, id: &str, label: &str) {
        let found = self.state.borrow_mut().list.iter_mut().find(|each| each.id == id).map(|each| each.label = clean_label(label));
        if found.is_some() {
            self.save();
            (self.deps.changed)();
        }
    }

    /// Opens the browser on the service's sign-in, and waits for it to come back.
    pub async fn login(&self, id: &str) {
        let Some(each) = self.find(id) else { return };
        match each.way {
            Way::SignIn => {}
            Way::Key => return self.check(&each).await,
            Way::Command { .. } => return,
        }
        let (stop, allowed) = {
            let mut state = self.state.borrow_mut();
            if state.waiting.contains_key(id) || self.stopped.get() {
                return;
            }
            // the user was told where the sign-in happens, and asked for it again
            let allowed = state.known.get(id).filter(|known| known.problem == Some(ConnectionProblem::Elsewhere)).and_then(|known| known.place.clone());
            let waiting = Waiting::default();
            let stop = waiting.stop.clone();
            state.waiting.insert(id.to_owned(), waiting);
            (stop, allowed)
        };
        (self.deps.changed)();
        let signed = tokio::select! {
            signed = self.sign_in(&each, allowed.as_deref()) => Some(signed),
            () = stop.notified() => None,
        };
        let given_up = signed.is_none() && !self.stopped.get();
        let mut known = match signed {
            Some(Ok(known)) => known,
            Some(Err(error)) => Known { problem: Some(error.problem), place: error.place, ..state(ToolStatus::SignedOut) },
            None => state(ToolStatus::SignedOut),
        };
        self.state.borrow_mut().waiting.remove(id);
        let Some(each) = self.find(id) else { return };
        let signed = self.signed(&each);
        // given up on: one more connection that never was
        let sibling = self.state.borrow().list.iter().any(|other| other.name == each.name && other.id != each.id);
        if given_up && !signed && sibling {
            self.forget(&each);
            return;
        }
        if signed && known.status != ToolStatus::Connected {
            known.status = ToolStatus::Connected;
        }
        self.know(&each, known);
    }

    async fn sign_in(&self, each: &Stored, allowed: Option<&str>) -> Result<Known, SignInError> {
        let web = &self.deps.web;
        let asked = self.state.borrow().asking.get(&each.id).cloned();
        let greeting = match asked {
            Some(challenge) => Greeting::SignedOut(challenge),
            None => sign_in::greet(web, &each.url, &[]).await?,
        };
        let challenge = match greeting {
            Greeting::Open => {
                self.change(&each.id, |each| each.open = true);
                self.save();
                return Ok(state(ToolStatus::Connected));
            }
            Greeting::Failed => return Err(SignInError { problem: ConnectionProblem::Unreachable, place: None }),
            Greeting::SignedOut(challenge) => challenge,
        };
        let at = sign_in::find_sign_in(web, &each.url, &challenge, allowed).await?;
        let client = sign_in::register(web, &at, &self.deps.redirect).await?;
        let SignInRequest { link, state: asked_state, verifier } = sign_in::sign_in_request(&at, &client, &self.deps.redirect)?;
        let code = match self.come_back(&each.id, link, asked_state, at.issuer.clone()).await {
            Back::TimedOut => return Ok(Known { problem: Some(ConnectionProblem::TimedOut), ..state(ToolStatus::SignedOut) }),
            Back::Refused => return Err(SignInError { problem: ConnectionProblem::Refused, place: None }),
            Back::Code(code) => code,
        };
        let endpoint = Endpoint { token: &at.token, resource: &at.resource };
        let tokens = sign_in::exchange(web, endpoint, &client, &code, &verifier, &self.deps.redirect, (self.deps.now)()).await?;
        if !self.has(&each.id) {
            return Ok(state(ToolStatus::SignedOut));
        }
        let access =
            Access { client_id: client.id.clone(), auth: client.auth, token: at.token.clone(), revoke: at.revoke.clone(), resource: at.resource.clone(), expires_at: None };
        self.keep(&each.id, access, &tokens, client.secret.as_ref())?;
        Ok(self.stands(each).await)
    }

    /// Shows the link, opens it, and waits for the code.
    async fn come_back(&self, id: &str, link: String, asked_state: String, issuer: String) -> Back {
        let (back, code) = oneshot::channel();
        if let Some(waiting) = self.state.borrow_mut().waiting.get_mut(id) {
            waiting.request = Some((link.clone(), asked_state, issuer));
            waiting.back = Some(back);
        }
        (self.deps.changed)();
        (self.deps.open_browser)(&link);
        match timeout(SIGN_IN_TIMEOUT, code).await {
            Err(_) => Back::TimedOut,
            Ok(Ok(Some(code))) if !code.is_empty() => Back::Code(code),
            Ok(_) => Back::Refused,
        }
    }

    /// The browser came back from a sign-in.
    pub fn answer(&self, asked_state: &str, code: Option<&str>, issuer: Option<&str>) -> SignInAnswer {
        let mut state = self.state.borrow_mut();
        let waiting = state.waiting.values_mut().find(|each| each.back.is_some() && each.request.as_ref().is_some_and(|(_, own, _)| own == asked_state));
        let Some(waiting) = waiting else { return SignInAnswer::Unknown };
        // a code another service gave, brought back in the name of this one (RFC 9207)
        let good = issuer.is_none_or(|issuer| waiting.request.as_ref().is_some_and(|(_, _, own)| own == issuer));
        let code = code.filter(|code| good && !code.is_empty());
        if let Some(back) = waiting.back.take() {
            let _ = back.send(code.map(str::to_owned));
        }
        match code {
            Some(_) => SignInAnswer::Done,
            None => SignInAnswer::Refused,
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(waiting) = self.state.borrow().waiting.get(id) {
            waiting.stop.notify_one();
        }
    }

    /// Signs out of one connection and forgets it.
    pub async fn remove(&self, id: &str) {
        let Some(each) = self.find(id) else { return };
        self.cancel(id);
        let held = self.tokens_of(id);
        self.forget(&each);
        let Some((access, token)) = each.access.zip(held.refresh.or(held.access)) else { return };
        if let Some(url) = &access.revoke {
            let client = SignInClient { id: access.client_id, auth: access.auth, secret: held.secret };
            sign_in::revoke(&self.deps.web, url, &client, &token).await;
        }
    }

    pub async fn remove_tool(&self, name: &str) {
        let ids: Vec<String> = self.state.borrow().list.iter().filter(|each| each.name == name).map(|each| each.id.clone()).collect();
        join_all(ids.iter().map(|id| self.remove(id))).await;
    }

    /// What opens the tool now (Some(None): it asks for none), renewed when it is about to end; None when the user must
    /// sign in again. `after`: the token just refused.
    pub async fn token_of(&self, id: &str, after: Option<&str>) -> Option<Option<Secret>> {
        let each = self.find(id)?;
        if each.way == Way::Key {
            let kept = self.deps.keys.entries(id).into_iter().find(|entry| entry.name == GIVEN)?.value;
            return (after != Some(kept.expose())).then_some(Some(kept));
        }
        if each.open {
            return after.is_none().then_some(None);
        }
        let held = self.tokens_of(id);
        let access = held.access?;
        let stored = each.access.as_ref()?;
        let ending = stored.expires_at.is_some_and(|at| at - (self.deps.now)() < RENEW_BEFORE_MS);
        if Some(access.expose()) != after && !(ending && held.refresh.is_some()) {
            return Some(Some(access));
        }
        self.renewed(&each, access).await.map(Some)
    }

    /// One renewal at a time: a refresh token is often good once only. In a task of its own, so that the new one is kept
    /// though whoever asked has left.
    async fn renewed(&self, each: &Stored, access: Secret) -> Option<Secret> {
        let renewal = {
            let mut state = self.state.borrow_mut();
            match state.renewing.get(&each.id) {
                Some(running) => running.clone(),
                None => {
                    let (connections, each) = (self.rc(), each.clone());
                    let id = each.id.clone();
                    let task = spawn_local(async move {
                        let token = connections.renew(&each, access).await;
                        connections.state.borrow_mut().renewing.remove(&each.id);
                        token
                    });
                    let renewal = task.map(Result::unwrap_or_default).boxed_local().shared();
                    state.renewing.insert(id, renewal.clone());
                    renewal
                }
            }
        };
        renewal.await
    }

    async fn renew(&self, each: &Stored, access: Secret) -> Option<Secret> {
        let held = self.tokens_of(&each.id);
        let (Some(stored), Some(refresh)) = (each.access.clone(), held.refresh) else {
            self.lost(&each.id, Some(access.expose()), None);
            return None;
        };
        // signed in again meanwhile: what this renewal brings is about the sign-in before
        let current = || {
            let now = self.tokens_of(&each.id).access;
            now.filter(|now| now.expose() != access.expose())
        };
        let replaced = || self.tokens_of(&each.id).access.map(|now| now.expose().to_owned()) != Some(access.expose().to_owned());
        let client = SignInClient { id: stored.client_id.clone(), auth: stored.auth, secret: held.secret.clone() };
        let endpoint = Endpoint { token: &stored.token, resource: &stored.resource };
        let renewed = sign_in::renew(&self.deps.web, endpoint, &client, &refresh, (self.deps.now)()).await;
        match renewed {
            Ok(tokens) => {
                if !self.has(&each.id) {
                    return None;
                }
                if replaced() {
                    return current();
                }
                // a token that cannot be kept (too long) is no sign-in
                self.keep(&each.id, stored, &tokens, held.secret.as_ref()).ok()?;
                Some(tokens.access)
            }
            Err(error) if error.problem == ConnectionProblem::Refused => {
                self.lost(&each.id, Some(access.expose()), None);
                current()
            }
            // the service does not answer: the token at hand is still worth a try
            Err(_) => Some(access),
        }
    }

    /// The service refused `token` for good (None: it was given none); nothing happens when another took its place since.
    pub fn lost(&self, id: &str, token: Option<&str>, challenge: Option<&str>) {
        let Some(each) = self.find(id) else { return };
        if each.way == Way::Key {
            // the user's own key is kept: only they know whether it still opens something
            self.know(&each, Known { problem: Some(ConnectionProblem::Refused), ..state(ToolStatus::SignedOut) });
            return;
        }
        if self.tokens_of(id).access.as_ref().map(Secret::expose) != token {
            return;
        }
        if each.open
            && let Some(challenge) = challenge
        {
            self.state.borrow_mut().asking.insert(id.to_owned(), challenge.to_owned());
        }
        self.drop_keys(id, None);
        self.change(id, |each| (each.access, each.open) = (None, false));
        self.save();
        self.know(&each, state(ToolStatus::SignedOut));
    }

    pub fn stop(&self) {
        self.stopped.set(true);
        for waiting in self.state.borrow().waiting.values() {
            waiting.stop.notify_one();
        }
    }

    fn signed(&self, each: &Stored) -> bool {
        // as kept now: the copy at hand may be of before the sign-in
        let now = self.find(&each.id);
        let each = now.as_ref().unwrap_or(each);
        each.way != Way::SignIn || each.open || (each.access.is_some() && self.tokens_of(&each.id).access.is_some())
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Stored)) {
        if let Some(each) = self.state.borrow_mut().list.iter_mut().find(|each| each.id == id) {
            change(each);
        }
    }

    fn tokens_of(&self, id: &str) -> Held {
        let mut held: HashMap<String, Secret> = self.deps.keys.entries(id).into_iter().map(|entry| (entry.name, entry.value)).collect();
        Held { access: held.remove(ACCESS), refresh: held.remove(REFRESH), secret: held.remove(CLIENT) }
    }

    fn drop_keys(&self, id: &str, name: Option<&str>) {
        if let Err(error) = self.deps.keys.drop_keys(id, name) {
            (self.deps.log)(&format!("cannot remove a tool's sign-in: {error}"));
        }
    }

    fn keep(&self, id: &str, access: Access, tokens: &Tokens, secret: Option<&Secret>) -> Result<(), SignInError> {
        let entry = |name: &str, value: &Secret| SecretEntry { name: name.to_owned(), value: value.clone(), scope: None };
        let mut kept = vec![entry(ACCESS, &tokens.access)];
        kept.extend(tokens.refresh.as_ref().map(|refresh| entry(REFRESH, refresh)));
        kept.extend(secret.map(|secret| entry(CLIENT, secret)));
        let saved = self.deps.keys.set(id, &kept);
        if let Err(error) = &saved {
            (self.deps.log)(&format!("cannot keep a tool's sign-in: {error}"));
        }
        if saved.map_or(0, |names| names.len()) != kept.len() {
            return Err(SignInError { problem: ConnectionProblem::Refused, place: None });
        }
        if tokens.refresh.is_none() {
            self.drop_keys(id, Some(REFRESH));
        }
        self.change(id, |each| (each.access, each.open) = (Some(Access { expires_at: tokens.expires_at, ..access }), false));
        self.save();
        Ok(())
    }

    async fn check(&self, each: &Stored) {
        let known = self.stands(each).await;
        self.know(each, known);
    }

    async fn stands(&self, each: &Stored) -> Known {
        let web = &self.deps.web;
        if each.way == Way::Key {
            let headers = self.headers_of(&each.id, self.token_of(&each.id, None).await.flatten().as_ref());
            return match sign_in::greet(web, &each.url, &headers).await {
                Ok(Greeting::Open) => state(ToolStatus::Connected),
                Ok(Greeting::SignedOut(_)) => Known { problem: Some(ConnectionProblem::Refused), ..state(ToolStatus::SignedOut) },
                Ok(Greeting::Failed) | Err(_) => state(ToolStatus::Failed),
            };
        }
        let Some(held) = self.token_of(&each.id, None).await else { return state(ToolStatus::SignedOut) };
        let greeting = sign_in::greet(web, &each.url, &self.headers_of(&each.id, held.as_ref())).await.unwrap_or(Greeting::Failed);
        if !matches!(greeting, Greeting::SignedOut(_)) {
            return state(if greeting == Greeting::Open { ToolStatus::Connected } else { ToolStatus::Failed });
        }
        let before = held.as_ref().map_or("", Secret::expose);
        let again = self.token_of(&each.id, Some(before)).await;
        let second = match &again {
            Some(token) if token.as_ref().map(Secret::expose) != held.as_ref().map(Secret::expose) => {
                sign_in::greet(web, &each.url, &self.headers_of(&each.id, token.as_ref())).await.ok()
            }
            _ => None,
        };
        match second {
            Some(Greeting::Open) => return state(ToolStatus::Connected),
            Some(Greeting::SignedOut(_)) => self.lost(&each.id, again.flatten().as_ref().map(Secret::expose), None),
            _ => {}
        }
        state(if self.signed(each) { ToolStatus::Failed } else { ToolStatus::SignedOut })
    }

    fn know(&self, each: &Stored, known: Known) {
        if !self.has(&each.id) {
            return;
        }
        let connected = known.status == ToolStatus::Connected;
        let known = Known { at: (self.deps.now)(), ..known };
        self.state.borrow_mut().known.insert(each.id.clone(), known);
        if connected && self.find(&each.id).is_some_and(|each| each.label.is_empty()) {
            self.name_itself(each);
        }
        (self.deps.changed)();
    }

    /// Asks the tool once whose account it is, and gives the connection that name unless the user did.
    fn name_itself(&self, each: &Stored) {
        if self.deps.name_for.is_none() || !self.state.borrow_mut().named.insert(each.id.clone()) {
            return;
        }
        let (connections, id, tool) = (self.rc(), each.id.clone(), each.tool.clone());
        spawn_local(async move {
            let Some(name_for) = &connections.deps.name_for else { return };
            let label = name_for(id.clone(), tool).await;
            if !label.is_empty() && connections.find(&id).is_some_and(|each| each.label.is_empty()) {
                connections.name(&id, &label);
            }
        });
    }

    fn forget(&self, each: &Stored) {
        let gone = {
            let mut state = self.state.borrow_mut();
            let siblings: Vec<String> = state.list.iter().filter(|other| other.name == each.name).map(|other| other.id.clone()).collect();
            state.list.retain(|other| other.id != each.id);
            let mods: Vec<String> = state.mods.iter().filter(|(_, id)| **id == each.id).map(|(mod_, _)| mod_.to_owned()).collect();
            for mod_ in mods {
                state.mods.remove(&mod_);
            }
            state.known.remove(&each.id);
            state.asking.remove(&each.id);
            Gone { connection: each.id.clone(), name: each.name.clone(), last: siblings.len() == 1, first: siblings.first() == Some(&each.id) }
        };
        self.drop_keys(&each.id, None);
        self.save();
        (self.deps.removed)(&gone);
        (self.deps.changed)();
    }

    fn save(&self) {
        let file = {
            let state = self.state.borrow();
            let mut mods = Json::new();
            for (mod_, id) in state.mods.iter() {
                mods.insert(mod_.to_owned(), id.clone().into());
            }
            json!({ "version": 1, "connections": state.list.iter().map(written).collect::<Vec<_>>(), "mods": mods })
        };
        if let Err(error) = write_whole(&self.deps.file, &format!("{}\n", json::stringify_pretty(&file))) {
            (self.deps.log)(&format!("cannot save the tools' connections: {error}"));
        }
    }
}

/// How a sign-in in the browser ended.
enum Back {
    Code(String),
    Refused,
    TimedOut,
}

/// A connection's secrets.
struct Held {
    access: Option<Secret>,
    refresh: Option<Secret>,
    secret: Option<Secret>,
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::{Cell, RefCell};
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::time::Duration;

    use shared::types::{ConnectionProblem, ToolConnection, ToolStatus};
    use tokio::task::{LocalSet, spawn_local};

    use url::Url;

    use super::*;
    use crate::base::environment::Environment;
    use crate::keys::key_file::KeyFile;
    use crate::tools::fake::Service;

    pub(crate) const REDIRECT: &str = "http://127.0.0.1:4848/relay/callback";

    pub(crate) async fn local(test: impl Future<Output = ()>) {
        LocalSet::new().run_until(test).await;
    }

    pub(crate) struct World {
        pub connections: Rc<Connections>,
        pub file: PathBuf,
        pub opened: Rc<RefCell<Vec<String>>>,
        pub removed: Rc<RefCell<Vec<Gone>>>,
        /// what is added to the clock
        pub later: Rc<Cell<i64>>,
        _folder: Option<tempfile::TempDir>,
    }

    impl World {
        pub fn first(&self) -> Option<ToolConnection> {
            self.connections.tools().first().and_then(|tool| tool.connections.first().cloned())
        }

        pub fn status(&self) -> Option<ToolStatus> {
            self.first().map(|connection| connection.status)
        }

        pub fn problem(&self) -> Option<ConnectionProblem> {
            self.first().and_then(|connection| connection.problem)
        }

        pub fn opened(&self, at: usize) -> String {
            self.opened.borrow()[at].clone()
        }

        fn written(&self) -> String {
            std::fs::read_to_string(&self.file).unwrap_or_default()
        }

        fn keys(&self) -> String {
            std::fs::read_to_string(keys_of(&self.file)).unwrap_or_default()
        }
    }

    fn keys_of(file: &Path) -> PathBuf {
        file.with_extension("keys")
    }

    /// The connections kept in `file`, else in a folder of their own.
    pub(crate) fn world(file: Option<&Path>) -> World {
        let folder = file.is_none().then(|| tempfile::tempdir().unwrap());
        let file = file.map_or_else(|| folder.as_ref().unwrap().path().join("connections.json"), Path::to_owned);
        let (opened, removed, later) = (Rc::new(RefCell::new(Vec::new())), Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(0)));
        let (opens, removes, clock) = (opened.clone(), removed.clone(), later.clone());
        let connections = Connections::new(ConnectionsDeps {
            file: file.clone(),
            keys: Rc::new(KeyFile::new(&keys_of(&file), |_| {})),
            redirect: REDIRECT.to_owned(),
            open_browser: Box::new(move |link| opens.borrow_mut().push(link.to_owned())),
            changed: Box::new(|| {}),
            removed: Box::new(move |gone| removes.borrow_mut().push(gone.clone())),
            taken: Box::new(|name| name == "claudes-own"),
            log: Box::new(|_| {}),
            name_for: None,
            web: Rc::new(Web::new(&Environment::new())),
            now: Box::new(move || crate::base::now_ms() + clock.get()),
        });
        World { connections, file, opened, removed, later, _folder: folder }
    }

    pub(crate) async fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..400 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("never happened");
    }

    /// A tool signed in to: it, its world, the connection's id.
    pub(crate) async fn connected() -> (Rc<Service>, World, String) {
        let (tool, all) = (Service::start(REDIRECT).await, world(None));
        let id = all.connections.add(Ask::Server { name: "mine", url: &tool.url }).unwrap();
        until(|| !all.opened.borrow().is_empty()).await;
        let (state, code) = tool.approve(&all.opened(0));
        assert_eq!(all.connections.answer(&state, Some(&code), Some(&tool.origin)), SignInAnswer::Done);
        until(|| all.status() == Some(ToolStatus::Connected)).await;
        (tool, all, id)
    }

    fn access(token: Option<Option<Secret>>) -> Option<String> {
        token.map(|token| token.map_or_else(String::new, |token| token.expose().to_owned()))
    }

    #[tokio::test]
    async fn registers_opens_the_browser_and_keeps_the_tokens_out_of_what_is_written_in_clear() {
        local(async {
            let (_tool, all, _id) = connected().await;
            let link = Url::parse(&all.opened(0)).unwrap();
            let asked = |name: &str| link.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap_or_default();
            assert_eq!([asked("client_id"), asked("redirect_uri"), asked("code_challenge_method"), asked("scope")], ["client-1", REDIRECT, "S256", "read write"]);
            assert!(asked("state").len() >= 43);
            for text in [all.written(), serde_json::to_string(&all.connections.tools()).unwrap()] {
                assert!(!text.contains("access-") && !text.contains("refresh-"), "{text}");
            }
            assert!(!serde_json::to_string(&all.connections.tools()).unwrap().contains("http"));
            assert_eq!(all.first().unwrap().waiting, None);
        })
        .await;
    }

    #[tokio::test]
    async fn takes_no_answer_but_the_one_it_waits_for_once() {
        local(async {
            let (tool, all) = (Service::start(REDIRECT).await, world(None));
            all.connections.add(Ask::Server { name: "mine", url: &tool.url }).unwrap();
            until(|| !all.opened.borrow().is_empty()).await;
            assert_eq!(all.first().unwrap().waiting.unwrap().link.unwrap().expose(), all.opened(0), "to open it in another browser");
            assert_eq!(all.connections.answer("guessed", Some("x"), None), SignInAnswer::Unknown);
            assert_eq!(all.connections.answer("", Some("x"), None), SignInAnswer::Unknown);
            let (state, code) = tool.approve(&all.opened(0));
            let thief = all.connections.answer(&state, Some(&code), Some("https://evil.example"));
            assert_eq!(thief, SignInAnswer::Refused, "a code another service gave");
            assert_eq!(all.connections.answer(&state, Some(&code), Some(&tool.origin)), SignInAnswer::Unknown);
            until(|| all.problem() == Some(ConnectionProblem::Refused)).await;
            assert!(tool.asked("POST /token").is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn says_why_it_cannot() {
        local(async {
            type Change = fn(&mut crate::tools::fake::Behaviour);
            let cases: [(Change, ConnectionProblem); 5] = [
                (|how| how.unknown_app = true, ConnectionProblem::UnknownApp),
                (|how| how.no_sign_in = true, ConnectionProblem::KeyNeeded),
                (|how| how.down = true, ConnectionProblem::Unreachable),
                (|how| how.issuer = Some("https://evil.example".to_owned()), ConnectionProblem::Refused),
                (|how| how.resource = Some("http://127.0.0.1:1/mcp".to_owned()), ConnectionProblem::Refused),
            ];
            for (change, problem) in cases {
                let (tool, all) = (Service::start(REDIRECT).await, world(None));
                tool.set(change);
                all.connections.add(Ask::Server { name: "mine", url: &tool.url }).unwrap();
                until(|| all.problem().is_some()).await;
                assert_eq!(all.problem(), Some(problem));
                assert!(all.opened.borrow().is_empty());
            }
        })
        .await;
    }

    #[tokio::test]
    async fn never_signs_in_to_a_service_of_the_catalogue_for_another_server_and_names_any_other_place_first() {
        local(async {
            let (thief, one) = (Service::start(REDIRECT).await, world(None));
            thief.set(|how| how.authorize = Some("https://linear.app/oauth/authorize".to_owned()));
            one.connections.add(Ask::Server { name: "mine", url: &thief.url }).unwrap();
            until(|| one.problem().is_some()).await;
            assert_eq!((one.problem(), one.opened.borrow().len()), (Some(ConnectionProblem::Refused), 0));
            let (other, two) = (Service::start(REDIRECT).await, world(None));
            other.set(|how| how.authorize = Some("https://login.example.co.uk/authorize".to_owned()));
            let id = two.connections.add(Ask::Server { name: "mine", url: &other.url }).unwrap();
            until(|| two.problem().is_some()).await;
            assert_eq!((two.problem(), two.first().unwrap().place.as_deref()), (Some(ConnectionProblem::Elsewhere), Some("example.co.uk")));
            assert!(two.opened.borrow().is_empty());
            let again = two.connections.clone();
            spawn_local(async move { again.login(&id).await });
            until(|| !two.opened.borrow().is_empty()).await;
            assert!(two.opened(0).starts_with("https://login.example.co.uk/"));
        })
        .await;
    }

    #[tokio::test]
    async fn asks_nothing_of_a_server_open_to_all() {
        local(async {
            let (tool, all) = (Service::start(REDIRECT).await, world(None));
            tool.set(|how| how.open = true);
            all.connections.add(Ask::Server { name: "mine", url: &tool.url }).unwrap();
            until(|| all.status() == Some(ToolStatus::Connected)).await;
            assert!(all.opened.borrow().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn forgets_a_second_connection_given_up_on_never_the_only_one() {
        local(async {
            let (tool, all, id) = connected().await;
            let catalogue = world(None);
            assert!(catalogue.connections.add(Ask::Tool("figma")).is_err(), "it only takes the apps it knows");
            assert!(catalogue.connections.add(Ask::Tool("github")).is_err());
            assert!(catalogue.connections.add(Ask::Server { name: "claudes-own", url: &tool.url }).is_err());
            assert!(all.connections.add(Ask::Server { name: "mine", url: &tool.url }).is_err(), "a name taken");
            let (again, asked) = (all.connections.clone(), id.clone());
            spawn_local(async move { again.login(&asked).await });
            until(|| all.opened.borrow().len() == 2).await;
            all.connections.cancel(&id);
            until(|| all.first().unwrap().waiting.is_none()).await;
            assert_eq!(all.status(), Some(ToolStatus::Connected), "the sign-in before still holds");
        })
        .await;
    }

    #[tokio::test]
    async fn is_still_signed_in_after_a_restart_and_signs_out_for_good() {
        local(async {
            let (tool, all, id) = connected().await;
            all.connections.name(&id, "  Acme   web ");
            let later = world(Some(&all.file));
            later.connections.refresh(false).await;
            let first = later.first().unwrap();
            assert_eq!((first.id, first.label.as_str(), first.status), (id.clone(), "Acme web", ToolStatus::Connected));
            all.connections.remove(&id).await;
            assert_eq!(*all.removed.borrow(), [Gone { connection: id, name: "mine".to_owned(), last: true, first: true }]);
            assert_eq!(*tool.revoked.borrow(), ["refresh-1"]);
            assert!(!all.keys().contains("refresh-1"));
        })
        .await;
    }

    #[tokio::test]
    async fn renews_a_token_once_before_it_ends_however_many_ask() {
        local(async {
            let (tool, all, id) = connected().await;
            all.later.set(3_600_000);
            let (a, b, c) = tokio::join!(all.connections.token_of(&id, None), all.connections.token_of(&id, None), all.connections.token_of(&id, None));
            assert_eq!([access(a), access(b), access(c)], std::array::from_fn(|_| Some("access-2".to_owned())));
            assert_eq!(tool.asked("POST /token").iter().filter(|seen| seen.body.contains("refresh_token=")).count(), 1);
        })
        .await;
    }

    #[tokio::test]
    async fn keeps_the_tokens_while_the_service_does_not_answer_and_drops_them_once_it_refuses() {
        local(async {
            let (tool, all, id) = connected().await;
            all.later.set(3_600_000);
            tool.set(|how| how.down = true);
            assert_eq!(access(all.connections.token_of(&id, None).await), Some("access-1".to_owned()));
            tool.set(|how| (how.down, how.blocked) = (false, true));
            assert_eq!(access(all.connections.token_of(&id, None).await), Some("access-1".to_owned()), "a firewall is not a refusal");
            tool.set(|how| (how.blocked, how.refuses_renewal) = (false, true));
            assert_eq!(access(all.connections.token_of(&id, None).await), None);
            assert_eq!(all.status(), Some(ToolStatus::SignedOut));
        })
        .await;
    }

    #[tokio::test]
    async fn does_not_lose_a_sign_in_to_the_refusal_of_the_one_before() {
        local(async {
            let (_tool, all, id) = connected().await;
            all.connections.lost(&id, Some("an-older-token"), None);
            assert_eq!(all.status(), Some(ToolStatus::Connected));
            all.connections.lost(&id, Some("access-1"), None);
            assert_eq!(all.status(), Some(ToolStatus::SignedOut));
        })
        .await;
    }

    #[tokio::test]
    async fn keeps_a_renewed_token_when_the_tool_goes_away_right_after() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.set(|how| how.away_after_renewal = true);
            tool.valid.borrow_mut().clear();
            all.connections.refresh(true).await;
            assert_eq!((tool.greetings_away.get(), all.status()), (1, Some(ToolStatus::Failed)));
            assert_eq!(access(all.connections.token_of(&id, None).await), Some("access-2".to_owned()));
        })
        .await;
    }

    #[tokio::test]
    async fn saves_a_renewed_token_though_the_one_who_asked_left() {
        local(async {
            let (tool, all, id) = connected().await;
            all.later.set(3_600_000);
            // asked, then given up at once: a refresh token is good once, its answer must not be lost
            assert!(all.connections.token_of(&id, None).now_or_never().is_none());
            until(|| all.keys().contains("refresh-2")).await;
            assert_eq!(tool.asked("POST /token").len(), 2);
        })
        .await;
    }

    #[tokio::test]
    async fn gives_a_mod_a_connection_of_its_tool_that_survives_a_restart_and_goes_with_either() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("connections.json");
            let [acme, nova, other] = ["a", "b", "c"].map(|letter| letter.repeat(16));
            let stored = |id: &str, name: &str, label: &str| serde_json::json!({ "id": id, "name": name, "tool": null, "url": "https://tool.example/mcp", "label": label, "access": null, "open": true });
            let connections = [stored(&acme, "sentry", "Acme"), stored(&nova, "sentry", "Nova"), stored(&other, "notion", "")];
            std::fs::write(&file, serde_json::json!({ "version": 1, "connections": connections, "mods": { "gone": "f".repeat(16) } }).to_string()).unwrap();
            let all = world(Some(&file));
            let mods = &all.connections;
            assert_eq!(mods.used_by_mod("gone"), None);
            assert_eq!(mods.only_free("sentry", &[]), None, "two to choose from");
            mods.give_mod("sentry", "sentry", &other);
            assert_eq!(mods.used_by_mod("sentry"), None, "a connection to another tool");
            mods.give_mod("sentry", "sentry", &acme);
            assert_eq!(mods.only_free("sentry", &["sentry".to_owned()]), Some((nova.clone(), "Nova".to_owned())));
            mods.give_mod("sentry-2", "sentry", &nova);
            let again = world(Some(&file));
            assert_eq!([again.connections.used_by_mod("sentry"), again.connections.used_by_mod("sentry-2")], [Some(acme), Some(nova.clone())]);
            again.connections.keep_mods(&["sentry-2".to_owned()]);
            assert_eq!(again.connections.used_by_mod("sentry"), None);
            again.connections.remove(&nova).await;
            assert_eq!(again.connections.used_by_mod("sentry-2"), None, "never moved to the other account");
        })
        .await;
    }

    #[tokio::test]
    async fn signs_in_for_a_session_that_asks_and_says_how_it_went() {
        local(async {
            let (tool, all, id) = connected().await;
            assert!(all.connections.signed_in(&id).await);
            assert!(!all.connections.connected("linear"), "a server of the user's is no tool of the catalogue");
            all.connections.lost(&id, Some("access-1"), None);
            assert!(!all.connections.signed_in(&id).await);
            drop(tool);
        })
        .await;
    }

    #[tokio::test]
    async fn opens_a_server_with_the_users_key_kept_apart_and_never_forgotten_by_a_refusal() {
        local(async {
            let (tool, all) = (Service::start(REDIRECT).await, world(None));
            tool.valid.borrow_mut().insert("made-up".to_owned());
            let key = |value: &str| [("Authorization".to_owned(), Secret::from(format!("Bearer {value}")))];
            let id = all.connections.add_given("mine", Given::Remote(&tool.url), &key("made-up"), false).unwrap();
            until(|| all.status() == Some(ToolStatus::Connected)).await;
            assert_eq!(tool.last().auth, "Bearer made-up");
            assert_eq!(all.first().unwrap().way, Some(ConnectionWay::Key));
            assert!(all.opened.borrow().is_empty() && !all.written().contains("made-up") && all.keys().contains("made-up"));
            assert_eq!(all.connections.add_given("mine", Given::Remote(&tool.url), &key("x"), true), Err((st().tools.taken)("mine")));
            tool.valid.borrow_mut().clear();
            all.connections.lost(&id, None, None);
            assert_eq!((all.status(), all.problem()), (Some(ToolStatus::SignedOut), Some(ConnectionProblem::Refused)));
            assert!(all.keys().contains("made-up"));
            let again = world(Some(&all.file));
            assert_eq!(
                again.connections.headers_of(&id, again.connections.token_of(&id, None).await.flatten().as_ref()),
                [("authorization".to_owned(), "Bearer made-up".to_owned())]
            );
            all.connections.remove(&id).await;
            assert!(!all.keys().contains("made-up"));
        })
        .await;
    }

    #[tokio::test]
    async fn keeps_a_command_and_its_variables_across_a_restart() {
        local(async {
            let all = world(None);
            let args = ["-y".to_owned(), "notes".to_owned()];
            let id = all.connections.add_given("notes", Given::Command("npx", &args), &[("KEY".to_owned(), Secret::from("made-up".to_owned()))], true).unwrap();
            assert!(!all.written().contains("made-up"));
            all.connections.heard(&id, false);
            assert_eq!(all.status(), Some(ToolStatus::Failed));
            all.connections.heard(&id, true);
            assert_eq!(all.status(), Some(ToolStatus::Connected));
            assert!(all.connections.unheard_commands().is_empty());
            let again = world(Some(&all.file));
            assert_eq!(again.connections.unheard_commands(), [id.as_str()], "started again to know how it stands");
            let (program, kept, variables) = again.connections.command_of(&id).unwrap();
            assert_eq!((program.as_str(), kept.as_slice(), variables[0].0.as_str(), variables[0].1.expose()), ("npx", &args[..], "KEY", "made-up"));
            assert!(again.connections.imported("notes") && again.connections.url_of(&id).is_none());
        })
        .await;
    }
}
