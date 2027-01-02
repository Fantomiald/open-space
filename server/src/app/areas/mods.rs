//! Mods.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::accounts::mods::tool_of_mod;
use shared::types::{ClientMessage, Forge, Hello, Language, ModInfo, OwnMessage, Record, Secret, SessionOptions, SessionState, SpawnedPolicy, VaultScope, WorkFailure, WorkItem};
use tokio::task::spawn_local;

use super::sessions::usual_agent;
use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::automation::watch::session_agent::from_automation;
use crate::base::json;
use crate::base::json::{Json, Value};
use crate::files::explorer::trash::move_to_trash;
use crate::git::changes::forges::run_cli;
use crate::git::changes::run::CliResult;
use crate::git::changes::work::placed;
use crate::i18n::st;
use crate::keys::vault::ShelfKind;
use crate::mods::services::{Connected, Deps, Gh, Kept, ServiceError, call_service};
use crate::mods::{ModKind, ModsOptions, mods_folder};
use crate::sessions::manager::{Refused, SessionManager, Started};
use crate::tools::http::Web;
use crate::web::http::sides;
use crate::web::security::mod_key;
use shared::accounts::mods::MOD_ACTED;
use shared::types::ModAnswer;

fn kit_dir(hub: &Hub) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dist = if hub.dev {
        root.join("public")
    } else if let Some(folder) = hub.env.get("OFFICE_DIST").filter(|folder| !folder.is_empty()) {
        PathBuf::from(folder)
    } else {
        std::env::current_exe().ok().and_then(|program| Some(program.parent()?.join("dist"))).filter(|folder| folder.is_dir()).unwrap_or_else(|| root.join("dist"))
    };
    dist.join("mod-kit")
}

fn options(cwd: String, text: String) -> SessionOptions {
    SessionOptions {
        cwd,
        model: None,
        effort: None,
        ultracode: None,
        fast_mode: None,
        permission_mode: None,
        name: None,
        text: Some(text),
        images: None,
        files: None,
        trust: None,
        resume_id: None,
        isolate: None,
        account: None,
        agent: None,
        background: None,
        provider: None,
        provider_model: None,
        r#ref: None,
        provider_options: None,
        ticket: None,
    }
}

struct WebMods {
    mods: Rc<crate::mods::Mods>,
    kit: PathBuf,
    port: u16,
    secret: Secret,
}

impl sides::Mods for WebMods {
    fn kit_dir(&self) -> PathBuf {
        self.kit.clone()
    }

    fn port(&self) -> u16 {
        self.port
    }

    fn key(&self, id: &str) -> Secret {
        mod_key(&self.secret, id)
    }

    fn file(&self, id: &str, relative: &str) -> Option<PathBuf> {
        self.mods.file(id, relative)
    }
}

/// The `gh` command, for a mod the user let read GitHub with it.
struct GhCli(bool);

impl Gh for GhCli {
    async fn run(&self, args: &[String]) -> Result<CliResult, ServiceError> {
        if !self.0 {
            return Err(ServiceError::failed((st().forges.off)("github")));
        }
        Ok(run_cli("gh", args, None).await)
    }
}

/// What the services of the mods are reached with.
struct Reached {
    hub: Rc<Hub>,
    mods: Rc<crate::mods::Mods>,
    web: Rc<Web>,
    kept: Rc<Kept>,
}

impl Deps for Reached {
    type Tool = Connected;
    type Web = Rc<Web>;
    type Cli = GhCli;

    fn env_of(&self, id: &str) -> Vec<(String, String)> {
        self.mods.env_of(id).iter().map(|(name, value)| (name.to_string(), value.expose().to_owned())).collect()
    }

    fn tool(&self, connection: &str) -> Connected {
        Connected { calls: self.hub.app().and_then(|app| app.tools.calls()), connection: connection.to_owned() }
    }

    fn web(&self) -> Rc<Web> {
        self.web.clone()
    }

    fn gh(&self) -> GhCli {
        GhCli(self.hub.app().is_some_and(|app| app.accounts.forges().is_on(&Forge::Github)))
    }

    async fn work(&self, forge: &Forge) -> Option<Result<(Vec<WorkItem>, Vec<WorkFailure>), String>> {
        let app = self.hub.app()?;
        let forges = app.accounts.forges();
        if !forges.is_on(forge) {
            return None;
        }
        let read = forges.work_of(forge).await;
        let Ok((mut items, failed)) = read else { return Some(read) };
        placed(&mut items, &app.sessions.manager.directories().await);
        Some(Ok((items, failed)))
    }

    fn kept(&self) -> Rc<Kept> {
        self.kept.clone()
    }
}

pub struct Mods {
    hub: Rc<Hub>,
    mods: RefCell<Option<Rc<crate::mods::Mods>>>,
    kit: PathBuf,
    web: Rc<Web>,
    kept: Rc<Kept>,
}

impl Mods {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let kit = kit_dir(hub);
        Self { hub: hub.clone(), mods: RefCell::default(), kit, web: Rc::new(Web::new(&hub.env)), kept: Rc::default() }
    }

    pub fn mods(&self) -> Result<Rc<crate::mods::Mods>, String> {
        self.mods.borrow().clone().ok_or_else(|| "the mods are not ready".to_owned())
    }

    /// The mods' pages.
    pub fn web(&self) -> Option<Rc<dyn sides::Mods>> {
        let mods = self.mods.borrow().clone()?;
        let config = self.hub.config();
        Some(Rc::new(WebMods { mods, kit: self.kit.clone(), port: u16::try_from(config.mods_port).unwrap_or(0), secret: self.hub.policy.borrow().secret.clone() }))
    }

    /// The mods deleted lately, by id: their keys wait with them.
    pub fn in_trash(&self) -> Record<String> {
        self.mods.borrow().as_ref().map(|mods| mods.in_trash()).unwrap_or_default()
    }

    /// A connection of the Tools page went: the mods that used it say so.
    pub fn announce(&self) {
        if let Some(mods) = self.mods.borrow().clone() {
            mods.announce();
        }
    }

    /// A key of the vault changed: the pages show which keys each mod has.
    pub fn keys_changed(&self) {
        if let Some(mods) = self.mods.borrow().clone() {
            self.hub.broadcast(OwnMessage::Mods { mods: mods.list() });
        }
    }

    fn language(&self) -> String {
        let english = self.hub.settings.borrow().preferences.language == Some(Language::En);
        if english { "en" } else { "fr" }.to_owned()
    }

    /// Installs a mod of the catalogue, with the connection of its tool when it can only mean one: the user picks among
    /// several.
    pub fn install_mod(&self, entry: &str, another: bool) -> Result<Option<ModInfo>, String> {
        let mods = self.mods()?;
        let tool = mods.catalog().into_iter().find(|each| each.id == entry).and_then(|each| tool_of_mod(each.connection.as_ref()));
        let copies: Vec<String> = mods.list().into_iter().filter(|each| each.manifest.catalog.as_ref().is_some_and(|from| from.id == entry)).map(|each| each.id).collect();
        let connections = self.hub.app().and_then(|app| app.tools.connections());
        let free = connections.as_ref().zip(tool).and_then(|(connections, tool)| connections.only_free(tool, &copies));
        let another = another.then(|| free.as_ref().map_or("", |(_, label)| label.as_str()));
        let made = mods.install(entry, &self.language(), another).map_err(|error| error.to_string())?;
        if let (Some(made), Some(connections), Some(tool), Some((id, _))) = (&made, connections, tool, &free)
            && !copies.contains(&made.id)
        {
            connections.give_mod(&made.id, tool, id);
            mods.announce();
        }
        Ok(made)
    }

    /// Asks a mod's service for one of its operations for an agent, as its page does; `acts`: the mod's windows then read
    /// again, as a refused move may have filled a field first.
    pub async fn call_for_agent(&self, mod_: &ModInfo, operation: &str, args: Json, acts: bool) -> Result<ModAnswer, String> {
        let reached = Reached { hub: self.hub.clone(), mods: self.mods()?, web: self.web.clone(), kept: self.kept.clone() };
        let answer = call_service(Some(mod_), operation, &args, &reached).await;
        if acts {
            self.hub.broadcast(OwnMessage::ModStore { id: mod_.id.clone(), name: MOD_ACTED.to_owned(), value: Value::from(crate::base::now_ms()) });
        }
        Ok(answer)
    }

    /// A mod and the session that writes it, for the page and the MCP tools.
    pub async fn make_mod(&self, request: &str, kind: ModKind, background: bool, by_run: Option<&str>) -> Result<(ModInfo, String), String> {
        let app = self.hub.app().ok_or_else(|| "the app is stopping".to_owned())?;
        let made = self.mods()?.create(request, kind).map_err(|error| error.to_string())?;
        let started = Started {
            afterwards: background.then_some(SpawnedPolicy::Hide),
            from_run: by_run.is_some(),
            run: by_run.and_then(|session| app.sessions.manager.run_of(session)),
            ..Started::default()
        };
        let words = &st().mods;
        let asked = match kind {
            ModKind::Window => (words.request)(request),
            ModKind::Banner => (words.banner)(request),
        };
        let options = SessionOptions { provider: Some(usual_agent(&self.hub, &app)), ..options(made.folder.clone(), asked) };
        match app.sessions.start_session(options, started).await {
            Ok((session, _)) => Ok((made, session.id)),
            Err(Refused::Said(why)) => Err(why),
            Err(Refused::TrustNeeded { cwd, code }) => Err((st().trust.entry)(&cwd, &format!("{code:?}"))),
        }
    }

    /// The change asked of a mod: to its open session, else to a new one in its folder.
    pub async fn change_mod(&self, id: &str, request: &str, background: bool, by_run: Option<&str>) -> Result<Option<String>, String> {
        let app = self.hub.app().ok_or_else(|| "the app is stopping".to_owned())?;
        let Some(found) = self.mods()?.list().into_iter().find(|each| each.id == id) else { return Ok(None) };
        let manager = &app.sessions.manager;
        let words = (st().mods.change)(request);
        // what a run asks never goes into a session of the user's: it would act there as the user
        let open =
            manager.list().into_iter().find(|session| session.cwd == found.folder && session.state != SessionState::Closed && (by_run.is_none() || from_automation(Some(session))));
        if let Some(open) = open {
            return manager.send(&open.id, &words, Vec::new(), Vec::new(), false).map(|()| Some(open.id));
        }
        let started = Started {
            afterwards: background.then_some(SpawnedPolicy::Hide),
            from_run: by_run.is_some(),
            run: by_run.and_then(|session| manager.run_of(session)),
            ..Started::default()
        };
        match manager.create(SessionOptions { provider: Some(usual_agent(&self.hub, &app)), ..options(found.folder, words) }, started).await {
            Ok(session) => Ok(Some(session.id)),
            Err(Refused::TrustNeeded { cwd, .. }) => Err((st().triggers.trust_needed)(&cwd)),
            Err(Refused::Said(why)) => Err(why),
        }
    }
}

/// Ends what runs in a folder about to go: Windows does not move a folder a process works in, such as that of the
/// session writing a mod.
async fn close_sessions_in(manager: &SessionManager, folder: &Path) {
    for session in manager.list().into_iter().filter(|session| Path::new(&session.cwd).starts_with(folder)) {
        // one gone meanwhile holds nothing
        let _ = manager.close(&session.id).await;
    }
}

impl Area for Mods {
    async fn start(&self) -> io::Result<()> {
        let app = self.hub.app().ok_or_else(|| io::Error::other("the app is gone"))?;
        let config = self.hub.config();
        let keys = app.accounts.key_shelf(ShelfKind::Mod);
        let hub = Rc::downgrade(&self.hub);
        let on_change = Box::new(move |mods: &[ModInfo]| {
            if let Some(hub) = hub.upgrade() {
                // none at all: the folder may only be out of reach
                if !mods.is_empty()
                    && let Some(connections) = hub.app().and_then(|app| app.tools.connections())
                {
                    connections.keep_mods(&mods.iter().map(|each| each.id.clone()).collect::<Vec<_>>());
                }
                hub.broadcast(OwnMessage::Mods { mods: mods.to_vec() });
            }
        });
        let used = Rc::downgrade(&self.hub);
        let uses = Box::new(move |id: &str| used.upgrade().and_then(|hub| hub.app()).and_then(|app| app.tools.connections()).and_then(|connections| connections.used_by_mod(id)));
        let log = {
            let hub = self.hub.clone();
            Box::new(move |message: &str| hub.log(message, None)) as Box<dyn Fn(&str)>
        };
        let working = Rc::downgrade(&self.hub);
        let trash = Box::new(move |path: PathBuf| {
            let folder = path.is_dir();
            let app = working.upgrade().and_then(|hub| hub.app());
            Box::pin(async move {
                if let Some(app) = app {
                    close_sessions_in(&app.sessions.manager, &path).await;
                }
                move_to_trash(&path, folder, None).await
            }) as futures_util::future::LocalBoxFuture<'static, io::Result<Option<PathBuf>>>
        });
        let mods = crate::mods::Mods::new(ModsOptions {
            folder: mods_folder(&config.data_dir),
            kit_dir: self.kit.clone(),
            seen_file: config.data_dir.join("mods-seen.json"),
            keys,
            trash_file: config.data_dir.join("mods-trashed.json"),
            trash,
            files_file: config.data_dir.join("mods-files.json"),
            home: self.hub.home.clone(),
            secret: self.hub.policy.borrow().secret.clone(),
            port: u16::try_from(config.mods_port).unwrap_or(0),
            on_change,
            log,
            catalog_dir: self.kit.parent().map(|dist| dist.join("mod-catalog")),
            uses,
        });
        mods.prepare()?;
        mods.update_untouched(&self.language());
        *self.mods.borrow_mut() = Some(mods);
        Ok(())
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            M::CreateMod { text, background, banner } => {
                let kind = if banner { ModKind::Banner } else { ModKind::Window };
                let (made, session_id) = self.make_mod(&text, kind, background, None).await?;
                self.hub.send(&from.page, OwnMessage::ModCreated { id: made.id, session_id });
            }
            M::ChangeMod { id, text } => drop(self.change_mod(&id, &text, true, None).await?),
            M::InstallMod { entry, another } => drop(self.install_mod(&entry, another)?),
            M::UpdateMod { id } => drop(self.mods()?.update(&id, &self.language()).map_err(|error| error.to_string())?),
            M::DeleteMod { id } => {
                self.mods()?.remove(&id).await.map_err(|error| error.to_string())?;
                if let Some(connections) = self.hub.app().and_then(|app| app.tools.connections()) {
                    connections.take_from_mod(&id);
                }
            }
            M::ConnectMod { id, env, connection } => {
                let mods = self.mods()?;
                let connections = self.hub.app().and_then(|app| app.tools.connections()).ok_or_else(|| "the tools are not ready".to_owned())?;
                match connection {
                    None => {
                        connections.take_from_mod(&id);
                        mods.connect(&id, &env.unwrap_or_default()).map_err(|error| error.to_string())?;
                    }
                    Some(connection) => {
                        if let Some(tool) = mods.list().into_iter().find(|each| each.id == id).and_then(|each| tool_of_mod(each.manifest.connection.as_ref())) {
                            connections.give_mod(&id, tool, &connection);
                        }
                    }
                }
                mods.announce();
            }
            M::DisconnectMod { id } => {
                let mods = self.mods()?;
                if let Some(connections) = self.hub.app().and_then(|app| app.tools.connections()) {
                    connections.take_from_mod(&id);
                }
                mods.disconnect(&id).map_err(|error| error.to_string())?;
                mods.announce();
            }
            M::AllowModFiles { id, files, allow } => self.mods()?.allow_files(&id, &files, allow)?,
            // Snowkite's own, for the page alone: never a service's, nor reached by an agent (call_for_agent). Answered at
            // once: nothing comes between the check and the write
            M::ModCall { id, call, operation, args } if matches!(operation.as_str(), "file-read" | "file-write") => {
                let answer = self.mods()?.file_call(&id, &operation, json::as_json(&args));
                self.hub.send(&from.page, OwnMessage::ModAnswer { call, answer });
            }
            // not waited for: a slow service never holds the page's other messages
            M::ModCall { id, call, operation, args } => {
                let reached = Reached { hub: self.hub.clone(), mods: self.mods()?, web: self.web.clone(), kept: self.kept.clone() };
                let page = from.page.clone();
                spawn_local(async move {
                    let mod_ = reached.mods.list().into_iter().find(|each| each.id == id);
                    let answer = call_service(mod_.as_ref(), &operation, json::as_json(&args), &reached).await;
                    reached.hub.send(&page, OwnMessage::ModAnswer { call, answer });
                });
            }
            M::ModSeen { id } => self.mods()?.mark_seen(&id).map_err(|error| error.to_string())?,
            M::ConfigureMod { id, settings } => self.mods()?.configure(&id, &settings).map_err(|error| error.to_string())?,
            M::ModEnv { id } => {
                let mods = self.mods()?;
                let env = mods.env_of(&id);
                self.hub.send(&from.page, OwnMessage::ModEnv { id: id.clone(), env });
                if let Some(vault) = self.hub.app().and_then(|app| app.accounts.vault()) {
                    let name = mods.list().into_iter().find(|mod_| mod_.id == id).map(|mod_| mod_.manifest.name).unwrap_or_else(|| id.clone());
                    vault.touch_owner(&VaultScope::Mod { id }, &name);
                }
            }
            M::ModStoreGet { id, name } => {
                let value = self.mods()?.stored(&id, &name);
                self.hub.send(&from.page, OwnMessage::ModStore { id, name, value });
            }
            M::ModStoreSet { id, name, value } => {
                if self.mods()?.store(&id, &name, value.clone()) {
                    self.hub.broadcast(OwnMessage::ModStore { id, name, value });
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut Hello, page: &Page) -> Vec<OwnMessage> {
        if let Some(mods) = self.mods.borrow().clone() {
            hello.mods = Some(mods.list());
            // a linked computer is told of no mod, nor of those this one can install
            if !page.computer() {
                hello.mod_catalog = Some(mods.catalog());
            }
        }
        Vec::new()
    }

    async fn shutdown(&self) {
        if let Some(mods) = self.mods.borrow().clone() {
            mods.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::{Value, json};
    use tokio::task::LocalSet;

    use super::*;
    use crate::app::App;
    use crate::app::tests::{Screen, app_from, page};
    use crate::base::environment::Environment;
    use crate::web::security::Principal;

    /// A built page with its kit and a catalogue of two mods, and an app on a data folder beside it.
    async fn app(folder: &Path) -> Rc<App> {
        let dist = folder.join("dist");
        fs::create_dir_all(dist.join("mod-kit")).unwrap();
        fs::write(dist.join("mod-kit/GUIDE.md"), "# rules\n").unwrap();
        fs::write(dist.join("mod-kit/starter.html"), "start\n").unwrap();
        for (id, connection, env) in [("tickets", "jira", json!([{ "name": "JIRA_SITE", "plain": true, "label": { "fr": "Site", "en": "Site" } }])), ("pulls", "github", json!([]))]
        {
            let own = dist.join("mod-catalog").join(id);
            fs::create_dir_all(&own).unwrap();
            let manifest = json!({ "version": 1, "connection": connection, "env": env, "name": { "fr": id, "en": id }, "description": { "fr": "", "en": "" } });
            fs::write(own.join("mod.json"), manifest.to_string()).unwrap();
            fs::write(own.join("index.html"), "page").unwrap();
        }
        let env =
            Environment::from([("OFFICE_DIR".to_owned(), folder.join("data").to_string_lossy().into_owned()), ("OFFICE_DIST".to_owned(), dist.to_string_lossy().into_owned())]);
        fs::create_dir_all(folder.join("data")).unwrap();
        let app = app_from(&folder.join("data"), env, None, Vec::new());
        app.accounts.start().await.unwrap();
        app.tools.start().await.unwrap();
        app.mods.start().await.unwrap();
        app
    }

    async fn send(app: &App, from: &Asker, message: Value) {
        let message: ClientMessage = serde_json::from_value(message).unwrap();
        assert!(app.mods.handle(message, from).await.unwrap().is_none(), "not answered");
    }

    /// The next message of a kind that passes.
    async fn told(screen: &mut Screen, kind: &str, passes: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = screen.next().await;
            if message["t"] == kind && passes(&message) {
                return message;
            }
        }
    }

    async fn asker(app: &App) -> (Asker, Screen) {
        let (page, screen) = page(app, Principal::Master, false).await;
        (Asker { page, from_device: false }, screen)
    }

    fn listed<'a>(message: &'a Value, id: &str) -> &'a Value {
        message["mods"].as_array().unwrap().iter().find(|each| each["id"] == id).unwrap_or(&Value::Null)
    }

    #[tokio::test]
    async fn installs_connects_and_disconnects_a_mod_from_the_pages_messages() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = app(folder.path()).await;
                let (from, mut screen) = asker(&app).await;
                send(&app, &from, json!({ "t": "installMod", "entry": "tickets" })).await;
                let mods = told(&mut screen, "mods", |_| true).await;
                assert_eq!((&listed(&mods, "tickets")["catalog"], &listed(&mods, "tickets")["connected"]), (&json!({ "id": "tickets", "version": 1 }), &json!(false)));
                send(&app, &from, json!({ "t": "connectMod", "id": "tickets", "env": [{ "name": "JIRA_SITE", "value": "acme" }] })).await;
                told(&mut screen, "mods", |message| listed(message, "tickets")["connected"] == true).await;
                send(&app, &from, json!({ "t": "disconnectMod", "id": "tickets" })).await;
                told(&mut screen, "mods", |message| listed(message, "tickets")["connected"] == false).await;
                // GitHub asks for no key: the user allows the gh command
                send(&app, &from, json!({ "t": "installMod", "entry": "pulls" })).await;
                send(&app, &from, json!({ "t": "connectMod", "id": "pulls", "connection": "gh" })).await;
                let mods = told(&mut screen, "mods", |message| listed(message, "pulls")["uses"] == "gh").await;
                assert_eq!(listed(&mods, "pulls")["connected"], true);
                send(&app, &from, json!({ "t": "deleteMod", "id": "pulls" })).await;
                assert_eq!(app.tools.connections().unwrap().used_by_mod("pulls"), None);
                app.mods.shutdown().await;
            })
            .await;
    }

    #[tokio::test]
    async fn answers_a_mods_call_to_the_page_that_asked_without_holding_the_other_messages() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = app(folder.path()).await;
                let (from, mut screen) = asker(&app).await;
                let call = |id: &str, call: &str| json!({ "t": "modCall", "id": id, "call": call, "operation": "pulls", "args": {} });
                send(&app, &from, call("nothing", "a")).await;
                let answer = told(&mut screen, "modAnswer", |_| true).await;
                assert_eq!((&answer["call"], &answer["answer"]["ok"], &answer["answer"]["reason"]), (&json!("a"), &json!(false), &json!("disconnected")));
                // GitHub is off in the settings: nothing is run
                send(&app, &from, json!({ "t": "installMod", "entry": "pulls" })).await;
                send(&app, &from, json!({ "t": "connectMod", "id": "pulls", "connection": "gh" })).await;
                send(&app, &from, call("pulls", "b")).await;
                let answer = told(&mut screen, "modAnswer", |_| true).await;
                assert_eq!((&answer["call"], &answer["answer"]["reason"], &answer["answer"]["message"]), (&json!("b"), &json!("failed"), &json!((st().forges.off)("github"))));
                app.mods.shutdown().await;
            })
            .await;
    }

    #[tokio::test]
    async fn greets_a_page_with_the_catalogue_but_not_a_linked_computer() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = app(folder.path()).await;
                let hello = |page: &Rc<Page>| {
                    let mut hello = app.hello_of_the_server();
                    app.mods.hello(&mut hello, page);
                    serde_json::to_value(hello).unwrap()
                };
                let (from, _screen) = asker(&app).await;
                let names: Vec<Value> = hello(&from.page)["modCatalog"].as_array().unwrap().iter().map(|entry| entry["id"].clone()).collect();
                assert_eq!(names, ["pulls", "tickets"]);
                let (computer, _other) = page(&app, Principal::Device { device_id: "d".to_owned() }, true).await;
                assert_eq!(hello(&computer).get("modCatalog"), None);
                app.mods.shutdown().await;
            })
            .await;
    }
}
