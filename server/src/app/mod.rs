//! The server put together: one area a part of it, and what goes between a page and them.

pub mod areas;
pub mod boot;
pub mod hub;
#[cfg(test)]
pub(crate) mod tests;

use std::cell::Cell;
use std::io;
use std::rc::Rc;

use serde_json::Value;
use shared::types::{ClientMessage, ComputerAnswer, EditorChoice, Hello, OwnMessage, ToastKind};
use tokio::task::{spawn_local, yield_now};

use areas::{
    Area, Asker, accounts::Accounts, automation::Automation, branches::Branches, browser::Browser, computer::Computer, devices::Devices, files::Files, machines::Machines,
    mcp::Mcp, messengers::Messengers, mods::Mods, sessions::Sessions, terminal::Terminal, usage::Usage,
};
use hub::{Hub, Page, Presence, Started};

use crate::base::once::Once;
use crate::devices::linked::computer_scope::computer_may;
use crate::devices::linked::device_scope::device_may;
use crate::i18n::st;
use crate::web::http::Connection;
use crate::web::messages::{parse_client_message, refusal};

pub struct App {
    pub hub: Rc<Hub>,
    pub machines: Machines,
    pub computer: Computer,
    pub browser: Browser,
    pub mcp: Mcp,
    pub accounts: Accounts,
    pub terminal: Terminal,
    pub sessions: Sessions,
    pub branches: Branches,
    pub usage: Usage,
    pub automation: Automation,
    pub messengers: Messengers,
    pub devices: Devices,
    pub mods: Mods,
    pub files: Files,
    /// the messages of the linked computers already applied
    once: Once,
    /// all that is kept was read
    ready: Cell<bool>,
}

/// What a page may already ask and no part of the server answers: the page is told rather than left waiting. Whoever
/// answers one of these takes it out of the list.
fn not_yet(message: &ClientMessage) -> bool {
    use ClientMessage as M;
    matches!(
        message,
        M::Tools { .. }
            | M::AddTool { .. }
            | M::AddServer { .. }
            | M::Connection { .. }
            | M::NameConnection { .. }
            | M::RemoveServer { .. }
            | M::ServerLogin { .. }
            | M::ServerLoginCancel { .. }
            | M::ServerLogout { .. }
            | M::Unread { .. }
            | M::Fork { .. }
            | M::PreviewRewind { .. }
            | M::Rewind { .. }
            | M::UndoRewind { .. }
            | M::Retry { .. }
            | M::ShowVersion { .. }
            | M::Git { .. }
            | M::GitFiles { .. }
            | M::GitAct { .. }
            | M::Pr { .. }
            | M::PrFiles { .. }
            | M::PrAct { .. }
            | M::InstallMod { .. }
            | M::UpdateMod { .. }
            | M::ConnectMod { .. }
            | M::DisconnectMod { .. }
            | M::ModCall { .. }
            | M::LinkTriggerKeys { .. }
            | M::Simulator { .. }
            | M::SimulatorInput { .. }
            | M::SimulatorApp { .. }
            | M::SimulatorSettings { .. }
            | M::ComputerForget { .. }
            | M::ComputerAnswer { answer: ComputerAnswer::Always, .. }
    )
}

/// The same with every area, in the order they start: what the sessions need before them, what needs them after.
macro_rules! every_area {
    ($app:expr, $area:ident => $body:expr) => {{
        let app = $app;
        {
            let $area = &app.machines;
            $body;
        }
        {
            let $area = &app.computer;
            $body;
        }
        {
            let $area = &app.browser;
            $body;
        }
        {
            let $area = &app.mcp;
            $body;
        }
        {
            let $area = &app.accounts;
            $body;
        }
        {
            let $area = &app.terminal;
            $body;
        }
        {
            let $area = &app.sessions;
            $body;
        }
        {
            let $area = &app.branches;
            $body;
        }
        {
            let $area = &app.usage;
            $body;
        }
        {
            let $area = &app.automation;
            $body;
        }
        {
            let $area = &app.messengers;
            $body;
        }
        {
            let $area = &app.devices;
            $body;
        }
        {
            let $area = &app.mods;
            $body;
        }
        {
            let $area = &app.files;
            $body;
        }
    }};
}

impl App {
    pub fn new(started: Started) -> Rc<Self> {
        Rc::new_cyclic(|app| {
            let hub = Hub::new(app.clone(), started);
            Self {
                machines: Machines::new(&hub),
                computer: Computer::new(&hub),
                browser: Browser::new(&hub),
                mcp: Mcp::new(&hub),
                accounts: Accounts::new(&hub),
                terminal: Terminal::new(&hub),
                sessions: Sessions::new(&hub),
                branches: Branches::new(&hub),
                usage: Usage::new(&hub),
                automation: Automation::new(&hub),
                messengers: Messengers::new(&hub),
                devices: Devices::new(&hub),
                mods: Mods::new(&hub),
                files: Files::new(&hub),
                once: Once::default(),
                ready: Cell::default(),
                hub,
            }
        })
    }

    /// Reads all that is kept, the saved sessions among it. A stop that comes meanwhile drops it where it is.
    pub async fn start(&self) -> io::Result<()> {
        every_area!(self, area => area.start().await?);
        every_area!(self, area => area.loaded().await);
        self.ready.set(true);
        Ok(())
    }

    /// Whether `start` went to its end.
    pub fn ready(&self) -> bool {
        self.ready.get()
    }

    /// The ports are open.
    pub fn listening(&self) {
        every_area!(self, area => area.listening());
    }

    /// Every key at hand now, masked in what is logged and shown: the server's own and what the areas hold.
    pub fn known_secrets(&self) -> Vec<String> {
        let mut known = vec![self.hub.policy.borrow().secret.expose().to_owned()];
        every_area!(self, area => known.extend(area.secrets()));
        known
    }

    /// A WebSocket let in: told what the server has, then heard until it is gone.
    pub fn connect(self: &Rc<Self>, connection: Connection) {
        let Connection { client, mut incoming, caller, address } = connection;
        let device = match &caller {
            crate::web::security::Principal::Master => None,
            crate::web::security::Principal::Device { device_id } => match self.devices.device(device_id) {
                Some(device) => Some(device),
                // unlinked since its upgrade: nothing tells what it was, so it gets nothing
                None => return client.terminate(),
            },
        };
        let computer = device.as_ref().is_some_and(|device| device.kind == shared::types::DeviceKind::Computer);
        let page = self.hub.join(client, &caller, computer, address);
        self.greet(&page);
        let app = self.clone();
        spawn_local(async move {
            while let Some(data) = incoming.recv().await {
                // cut off (unlinked, revoked): what was already on its way is not run
                if !app.hub.connected(&page) || page.client.was_cut() {
                    break;
                }
                app.hear(&page, data);
                // it runs as far as its first wait before the next one is read, as they were received
                yield_now().await;
            }
            app.hub.leave(&page);
            every_area!(&app, area => area.closed(&page));
        });
    }

    fn greet(&self, page: &Page) {
        let mut hello = self.hello_of_the_server();
        let mut after = Vec::new();
        every_area!(self, area => after.extend(area.hello(&mut hello, page)));
        self.hub.send(page, OwnMessage::Hello(Box::new(hello)));
        self.hub.send(page, OwnMessage::Agents { agents: self.hub.agents.borrow().list() });
        for message in after {
            self.hub.send(page, message);
        }
    }

    /// What no area owns of the first message; they fill the rest.
    fn hello_of_the_server(&self) -> Hello {
        let hub = &self.hub;
        let config = hub.config();
        let settings = hub.settings.borrow();
        Hello {
            claude: hub.claude_info(),
            roots: config.roots.iter().map(|root| root.to_string_lossy().into_owned()).collect(),
            sessions: Vec::new(),
            commands: Vec::new(),
            folder_commands: Default::default(),
            models: Vec::new(),
            quota: None,
            build: hub.build.clone(),
            absence: None,
            active_at: None,
            capabilities: Some(shared::accounts::app::CAPABILITIES.iter().map(|capability| capability.as_str().to_owned()).collect()),
            crew: hub.crew.borrow().list(),
            preferences: Box::new(settings.preferences.clone()),
            onboarded: settings.onboarded,
            roots_locked: config.roots_locked,
            claude_defaults: hub.claude_defaults.borrow().clone(),
            app_update: hub.app_update.borrow().clone(),
            worker_status: None,
            worker_details: None,
            catalog_found: None,
            limit_questions: None,
            browsers: Default::default(),
            browser_available: false,
            machines: None,
            mods: None,
            editors: Some(crate::terminal::desktop::installed_editors().iter().map(|editor| EditorChoice { id: editor.id.clone(), name: editor.name.to_owned() }).collect()),
            computers: None,
            computer_support: None,
            version: None,
            boot: None,
            device: None,
            android_support: None,
            ios_folders: None,
            mod_catalog: None,
            simulator_apps: None,
            simulator_support: None,
            simulators: None,
        }
    }

    /// One message of a page: checked, then passed to whoever answers it. Returns at once.
    fn hear(self: &Rc<Self>, page: &Rc<Page>, data: String) {
        if self.hub.stopping() {
            return self.hub.send(page, OwnMessage::Toast { kind: ToastKind::Error, text: st().server.stopping_retry.to_owned(), r#ref: None, back: None });
        }
        // a number JavaScript would take and serde refuses reads as no message, as anything that is not JSON
        let raw: Value = serde_json::from_str(&data).unwrap_or_default();
        let message = parse_client_message(&raw, &self.hub.home);
        let app = self.clone();
        let page = page.clone();
        spawn_local(async move {
            match page.device_id().filter(|_| page.computer()).map(str::to_owned) {
                // a linked computer sends again what it never saw taken: applied once (base/once.rs)
                Some(device_id) => {
                    let took = |mid: &str| app.hub.send(&page, OwnMessage::Took { mid: mid.to_owned() });
                    app.once.apply(&device_id, &raw, app.receive(&page, &raw, message), took).await;
                }
                None => app.receive(&page, &raw, message).await,
            }
        });
    }

    async fn receive(&self, page: &Rc<Page>, raw: &Value, message: Option<ClientMessage>) {
        let Some(message) = message else { return self.devices.unread(raw, page) };
        let permissions = self.hub.settings.borrow().preferences.device_permissions.clone();
        // a device's scope: what it may not do is refused here, whatever its page shows
        if let Some(device_id) = page.device_id() {
            let allowed = if page.computer() { computer_may(&message) } else { device_may(&message, &permissions, self.devices.pairing_kind().as_ref()) };
            if !allowed {
                return self.hub.send(page, refusal(&message, st().devices.forbidden).message);
            }
            self.devices.touch(device_id, &page.address);
        }
        let from = Asker { page: page.clone(), from_device: page.device_id().is_some() && (page.computer() || !permissions.full) };
        // about a machine or a session of one: passed on to it, never handled here
        if self.machines.route(&message, &from) {
            return;
        }
        match &message {
            ClientMessage::Presence { active, input, .. } => return self.presence(page, *active, *input),
            ClientMessage::StopLogs => return page.reads_log.set(false),
            ClientMessage::GetLogs => page.reads_log.set(true),
            _ => {}
        }
        // what a failure says, worked out while the message is still here
        let mut refused = refusal(&message, "").message;
        if let Err(why) = self.handle(message, &from).await {
            if let OwnMessage::Toast { text, .. } = &mut refused {
                *text = why;
            }
            self.hub.send(page, refused);
        }
    }

    /// The first area that takes it answers it; one not plugged in yet leaves it unanswered.
    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<(), String> {
        if not_yet(&message) {
            return Err(st().server.not_yet.to_owned());
        }
        let mut left = Some(message);
        every_area!(self, area => if let Some(message) = left.take() {
            left = area.handle(message, from).await?;
        });
        match left {
            Some(ClientMessage::GetLogs) => self.hub.send(&from.page, OwnMessage::Logs { entries: self.hub.logs(), cleared: false }),
            Some(ClientMessage::ClearLogs) => {
                self.hub.server_log.clear();
                self.hub.broadcast(OwnMessage::Logs { entries: Vec::new(), cleared: true });
            }
            _ => {}
        }
        Ok(())
    }

    /// A page saying whether it is in front.
    fn presence(&self, page: &Page, active: bool, input: bool) {
        let before = page.presence.get().unwrap_or_default();
        // the user touching a page counts for this computer's pages only: a phone's own counts by being in front
        let input_at = if page.is_master() && input { crate::base::now_ms() } else { before.input_at };
        page.presence.set(Some(Presence { active, input_at }));
        if page.device_id().is_some() {
            self.devices.page_moved(page, before.active, active);
        }
        if (page.is_master() && input) || (!page.is_master() && active) {
            self.usage.user_active();
        }
    }

    /// The stop, in order: what watches and drives goes first, the sessions last, their list saved.
    pub async fn shutdown(&self) {
        self.usage.shutdown().await;
        self.terminal.shutdown().await;
        self.computer.shutdown().await;
        self.browser.shutdown().await;
        self.messengers.shutdown().await;
        self.mods.shutdown().await;
        self.files.shutdown().await;
        self.devices.shutdown().await;
        self.machines.shutdown().await;
        self.branches.shutdown().await;
        self.accounts.shutdown().await;
        self.mcp.shutdown().await;
        // its scripts go, then what waits for a place is kept in its session's queue
        self.automation.shutdown().await;
        self.sessions.shutdown().await;
    }
}
