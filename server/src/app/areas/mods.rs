//! Mods.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::types::{ClientMessage, Hello, ModInfo, OwnMessage, Record, Secret, SessionOptions, SpawnedPolicy, VaultScope};

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::files::explorer::trash::move_to_trash;
use crate::i18n::st;
use crate::keys::vault::ShelfKind;
use crate::mods::{ModsOptions, mods_folder};
use crate::sessions::manager::{Refused, Started};
use crate::web::http::sides;
use crate::web::security::mod_key;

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

pub struct Mods {
    hub: Rc<Hub>,
    mods: RefCell<Option<Rc<crate::mods::Mods>>>,
    kit: PathBuf,
}

impl Mods {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let kit = kit_dir(hub);
        Self { hub: hub.clone(), mods: RefCell::default(), kit }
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

    /// A key of the vault changed: the pages show which keys each mod has.
    pub fn keys_changed(&self) {
        if let Some(mods) = self.mods.borrow().clone() {
            self.hub.broadcast(OwnMessage::Mods { mods: mods.list() });
        }
    }

    /// A mod and the session that writes it, for the page and the MCP tools.
    pub async fn make_mod(&self, request: &str, background: bool, from_run: bool) -> Result<(ModInfo, String), String> {
        let app = self.hub.app().ok_or_else(|| "the app is stopping".to_owned())?;
        let made = self.mods()?.create(request).map_err(|error| error.to_string())?;
        let started = Started { afterwards: background.then_some(SpawnedPolicy::Hide), from_run, ..Started::default() };
        match app.sessions.start_session(options(made.folder.clone(), (st().mods.request)(request)), started).await {
            Ok((session, _)) => Ok((made, session.id)),
            Err(Refused::Said(why)) => Err(why),
            Err(Refused::TrustNeeded { cwd, code }) => Err((st().trust.entry)(&cwd, &format!("{code:?}"))),
        }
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
                hub.broadcast(OwnMessage::Mods { mods: mods.to_vec() });
            }
        });
        let log = {
            let hub = self.hub.clone();
            Box::new(move |message: &str| hub.log(message, None)) as Box<dyn Fn(&str)>
        };
        let trash = Box::new(|path: PathBuf| {
            let folder = path.is_dir();
            Box::pin(async move { move_to_trash(&path, folder, None).await }) as futures_util::future::LocalBoxFuture<'static, io::Result<Option<PathBuf>>>
        });
        let mods = crate::mods::Mods::new(ModsOptions {
            folder: mods_folder(&config.data_dir),
            kit_dir: self.kit.clone(),
            seen_file: config.data_dir.join("mods-seen.json"),
            keys,
            trash_file: config.data_dir.join("mods-trashed.json"),
            trash,
            secret: self.hub.policy.borrow().secret.clone(),
            port: u16::try_from(config.mods_port).unwrap_or(0),
            on_change,
            log,
            catalog_dir: None,
            uses: Box::new(|_| None),
        });
        mods.prepare()?;
        *self.mods.borrow_mut() = Some(mods);
        Ok(())
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            M::CreateMod { text, background } => {
                let (made, session_id) = self.make_mod(&text, background, false).await?;
                self.hub.send(&from.page, OwnMessage::ModCreated { id: made.id, session_id });
            }
            M::DeleteMod { id } => self.mods()?.remove(&id).await.map_err(|error| error.to_string())?,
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

    fn hello(&self, hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        if let Some(mods) = self.mods.borrow().clone() {
            hello.mods = Some(mods.list());
        }
        Vec::new()
    }

    async fn shutdown(&self) {
        if let Some(mods) = self.mods.borrow().clone() {
            mods.stop();
        }
    }
}
