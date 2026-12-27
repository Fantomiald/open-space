//! Files and notices of a machine.
//!
//! What passes between the pages of this computer and the machines it drives (machines/link).
//! One standing link to each machine, for its state and the last sessions known, and one of its own for each open page,
//! so that what is per page on a server stays per page (the terminal attached, the search of conversations). A message
//! of a page that names a machine goes there or nowhere: it is never handled here.

mod files;
mod notices;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io;
use std::rc::{Rc, Weak};
use std::time::Duration;

use shared::accounts::machines::{QUIET, named_machine};
use shared::types::{AttentionKind, ClientMessage, MachineInfo, MachineKnown, MachineLinking, MachineState, Num, OwnMessage, ServerMessage, SessionInfo, SessionOptions};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::timeout;

pub use files::{Find, Linked, MachineFilesOptions, machine_files};
use notices::{MachineNotices, as_notified};

use crate::agents::specs::limit_question::random_id;
use crate::devices::linked::device_scope::{device_may_switch, device_session};
use crate::i18n::st;
use crate::machines::link::{Dial, LinkOptions, Machine, MachineLink, Machines, PairOptions, Timing};
use crate::web::messages::{refusal, typed_in};

/// How long a machine has to start a session.
pub const START: Duration = Duration::from_secs(60);
/// How often a machine being linked is asked whether its user answered.
pub const POLL: Duration = Duration::from_millis(1500);

pub struct RelayOptions {
    pub machines: Rc<Machines>,
    /// the version of Snowkite here
    pub version: String,
    /// this computer's home folder
    pub home: String,
    /// the name this computer gives itself to a machine it links
    pub name: String,
    /// the list of machines, or the link being made, changed: `message()` again to the pages
    pub on_change: Box<dyn Fn()>,
    /// a session of a machine starts to wait for the user, told once whatever the link does (notices.rs)
    pub on_attention: Box<dyn Fn(AttentionKind, SessionInfo)>,
    pub dial: Rc<dyn Dial>,
    pub timing: Timing,
    /// [`POLL`], but for the tests
    pub poll: Duration,
}

/// What the standing link knows of a machine.
#[derive(Default)]
struct Known {
    sessions: Vec<SessionInfo>,
    claude: bool,
    /// the sessions asked of the machine by `start`, by their ref, until it says they started or why not
    starting: HashMap<String, oneshot::Sender<Result<SessionInfo, String>>>,
}

impl Known {
    fn session(&self, id: &str) -> Option<&SessionInfo> {
        self.sessions.iter().find(|session| session.id == id)
    }

    fn started(&mut self, reference: &str, outcome: Result<SessionInfo, String>) {
        if let Some(starting) = self.starting.remove(reference) {
            let _ = starting.send(outcome);
        }
    }

    /// Under its id, at the place it already had.
    fn keep(&mut self, session: &SessionInfo) {
        if let Some(reference) = &session.r#ref {
            self.started(reference, Ok(session.clone()));
        }
        match self.sessions.iter_mut().find(|known| known.id == session.id) {
            Some(known) => known.clone_from(session),
            None => self.sessions.push(session.clone()),
        }
    }

    fn hear(&mut self, message: &OwnMessage) {
        match message {
            OwnMessage::Machine(snapshot) => {
                self.sessions.clear();
                for session in &snapshot.sessions {
                    self.keep(session);
                }
                self.claude = snapshot.hello.claude.found;
            }
            OwnMessage::Session { session } => self.keep(session),
            OwnMessage::Forgotten { session_id } => self.sessions.retain(|session| session.id != *session_id),
            OwnMessage::Claude { claude } => self.claude = claude.found,
            OwnMessage::Toast { r#ref: Some(reference), text, .. } => self.started(reference, Err(text.clone())),
            OwnMessage::TrustNeeded { cwd, .. } => {
                for (_, starting) in self.starting.drain() {
                    let _ = starting.send(Err((st().machines.trust_there)(cwd)));
                }
            }
            _ => {}
        }
    }
}

struct Standing {
    link: MachineLink,
    known: Rc<RefCell<Known>>,
}

type ToPage = Rc<dyn Fn(ServerMessage)>;

/// An open page: what it is sent, and its link to each machine.
struct Page {
    send: ToPage,
    links: HashMap<String, MachineLink>,
}

struct Inner {
    options: RelayOptions,
    standing: RefCell<HashMap<String, Standing>>,
    pages: RefCell<HashMap<u64, Page>>,
    last_page: Cell<u64>,
    notices: RefCell<MachineNotices>,
    linking: RefCell<Option<MachineLinking>>,
    pairing: RefCell<Option<AbortHandle>>,
    /// the pairing `linking` tells of: one given up says nothing more
    attempt: Cell<u64>,
}

impl Inner {
    /// the machines that still know this computer
    fn linked(&self) -> Vec<String> {
        self.options.machines.list().into_iter().filter(|machine| machine.cookie.is_some()).map(|machine| machine.id).collect()
    }

    fn open(&self, id: &str, on_message: impl Fn(ServerMessage) + 'static, on_state: impl Fn(MachineState) + 'static) -> MachineLink {
        let RelayOptions { machines, version, home, dial, timing, .. } = &self.options;
        MachineLink::new(LinkOptions {
            machines: machines.clone(),
            id: id.to_owned(),
            version: version.clone(),
            home: home.clone(),
            on_message: Box::new(on_message),
            on_state: Box::new(on_state),
            dial: dial.clone(),
            timing: *timing,
        })
    }

    /// A page's own link to a machine; the page is told when it drops, as `message()` tells of the standing one.
    fn open_for(&self, id: &str, send: &ToPage) -> MachineLink {
        let (send, cut, machine) = (send.clone(), send.clone(), id.to_owned());
        let on_state = move |state| {
            if state != MachineState::Online {
                cut(ServerMessage { message: OwnMessage::MachineCut { id: machine.clone() }, machine: None });
            }
        };
        self.open(id, move |message| send(message), on_state)
    }

    fn follow(self: &Rc<Self>, id: &str) -> Standing {
        let known: Rc<RefCell<Known>> = Rc::default();
        let (relays, machine, heard) = (Rc::downgrade(self), id.to_owned(), known.clone());
        let on_message = move |message: ServerMessage| {
            let Some(relays) = relays.upgrade() else { return };
            heard.borrow_mut().hear(&message.message);
            let told = relays.notices.borrow_mut().hear(&machine, &message.message);
            for (kind, session) in told {
                (relays.options.on_attention)(kind, relays.named(&machine, session));
            }
        };
        let (relays, seen) = (Rc::downgrade(self), known.clone());
        let on_state = move |state| {
            // a machine that cannot be worked with shows no session
            if matches!(state, MachineState::Older | MachineState::Newer | MachineState::Revoked) {
                seen.borrow_mut().sessions.clear();
            }
            if let Some(relays) = relays.upgrade() {
                (relays.options.on_change)();
            }
        };
        Standing { link: self.open(id, on_message, on_state), known }
    }

    fn named(&self, id: &str, session: SessionInfo) -> SessionInfo {
        as_notified(session, &self.options.machines.get(id).map(|machine| machine.name).unwrap_or_default())
    }

    fn info(&self, Machine { id, name, address, cookie, .. }: Machine) -> MachineInfo {
        let standing = self.standing.borrow();
        let link = standing.get(&id).map(|standing| &standing.link);
        let state = match cookie {
            Some(_) => link.map_or(MachineState::Connecting, MachineLink::state),
            None => MachineState::Revoked,
        };
        let version = link.and_then(MachineLink::version);
        let seen_at = link.and_then(MachineLink::seen_at).map(|at| Num(at as f64));
        MachineInfo { id, name, address: Some(address), state, version, seen_at }
    }

    /// Opens the links of a machine just linked, closes every one of a machine that is gone.
    fn sync(self: &Rc<Self>) {
        let linked = self.linked();
        let known: HashSet<String> = self.options.machines.list().into_iter().map(|machine| machine.id).collect();
        {
            let mut standing = self.standing.borrow_mut();
            standing.retain(|id, _| {
                let kept = known.contains(id);
                if !kept {
                    self.notices.borrow_mut().forget(id);
                }
                kept
            });
            for id in &linked {
                standing.entry(id.clone()).or_insert_with(|| self.follow(id));
            }
        }
        for page in self.pages.borrow_mut().values_mut() {
            page.links.retain(|id, _| known.contains(id));
            for id in &linked {
                page.links.entry(id.clone()).or_insert_with(|| self.open_for(id, &page.send));
            }
        }
        (self.options.on_change)();
    }

    /// Says where the pairing `attempt` stands, unless it was given up.
    fn tell(&self, attempt: u64, linking: Option<MachineLinking>) {
        if self.attempt.get() != attempt {
            return;
        }
        *self.linking.borrow_mut() = linking;
        (self.options.on_change)();
    }

    fn give_up_pairing(&self) {
        self.attempt.set(self.attempt.get() + 1);
        if let Some(pairing) = self.pairing.borrow_mut().take() {
            pairing.abort();
        }
    }

    /// Passes on to the machine `id` what a page sent; what the page is told when it does not go.
    fn pass(&self, page: u64, id: &str, message: &ClientMessage, kind: &str, phone: bool) -> Option<ServerMessage> {
        let Some(machine) = self.options.machines.get(id) else { return Some(refused(message, st().machines.gone)) };
        let (standing, pages) = (self.standing.borrow(), self.pages.borrow());
        let link = pages.get(&page).and_then(|page| page.links.get(id)).filter(|link| link.state() == MachineState::Online);
        let (Some(standing), Some(link)) = (standing.get(id), link) else {
            let text = (st().machines.offline)(&machine.name);
            // the page waits for this answer to show why no tab opened
            if let ClientMessage::TerminalOpen { request_id, .. } = message {
                let opened = OwnMessage::TerminalOpened { request_id: request_id.clone(), terminal_id: None, error: Some(text) };
                return Some(ServerMessage { message: opened, machine: Some(id.to_owned()) });
            }
            return (!QUIET.contains(&kind)).then(|| refused(message, &text));
        };
        let sent = if phone { of_phone(message, &standing.known.borrow()) } else { Some(Cow::Borrowed(message)) };
        let Some(sent) = sent else { return Some(refused(message, st().devices.forbidden)) };
        (!link.send(&sent)).then(|| refused(message, &(st().machines.not_there)(&machine.name)))
    }
}

/// The answer to a message that did not go, with what was typed in it, for the page to put back.
fn refused(message: &ClientMessage, text: &str) -> ServerMessage {
    let mut answer = refusal(message, text);
    if let OwnMessage::Toast { back, .. } = &mut answer.message {
        *back = typed_in(message).map(|typed| vec![typed]);
    }
    answer
}

/// A message as a phone's scope lets it go to a machine, held to what it may start or move here (device_scope.rs); None
/// when it may not.
fn of_phone<'a>(message: &'a ClientMessage, known: &Known) -> Option<Cow<'a, ClientMessage>> {
    match message {
        ClientMessage::Create { options, machine } => {
            // no account of the machine: the phone does not know which one is paid per use
            let options = device_session((**options).clone(), |_| true, known.claude)?;
            Some(Cow::Owned(ClientMessage::Create { options: Box::new(options), machine: machine.clone() }))
        }
        ClientMessage::SwitchProvider { session_id, to } if !device_may_switch(to, known.session(session_id)) => None,
        _ => Some(Cow::Borrowed(message)),
    }
}

/// A page's side of the relays; dropping it closes the page's links.
pub struct PageRelay {
    relays: Weak<Inner>,
    page: u64,
    send: ToPage,
}

impl PageRelay {
    /// Passes on what a page sent about a machine (`phone`: a phone without full access); false for what is this
    /// computer's.
    pub fn route(&self, message: &ClientMessage, phone: bool) -> bool {
        // what cannot be read for the machine it names goes nowhere
        let Ok(raw) = serde_json::to_value(message) else { return true };
        let Some(id) = named_machine(&raw) else { return false };
        let answer = self.relays.upgrade().and_then(|relays| relays.pass(self.page, &id, message, raw["t"].as_str().unwrap_or_default(), phone));
        // told once nothing is borrowed
        if let Some(answer) = answer {
            (self.send)(answer);
        }
        true
    }
}

impl Drop for PageRelay {
    fn drop(&mut self) {
        if let Some(relays) = self.relays.upgrade() {
            let closed = relays.pages.borrow_mut().remove(&self.page);
            // what this page sent and the machine has not taken yet still goes, with the page closed or reloaded
            if let Some(page) = &closed {
                let standing = relays.standing.borrow();
                for (id, link) in &page.links {
                    if let Some(standing) = standing.get(id) {
                        standing.link.adopt(link);
                    }
                }
            }
            drop(closed);
        }
    }
}

/// The links to the machines, in tasks of their own: called in a `LocalSet`. Dropping it closes them all.
pub struct MachineRelays {
    inner: Rc<Inner>,
}

impl Drop for MachineRelays {
    fn drop(&mut self) {
        self.close();
    }
}

impl MachineRelays {
    pub fn new(options: RelayOptions) -> Self {
        let inner = Rc::new(Inner {
            options,
            standing: RefCell::default(),
            pages: RefCell::default(),
            last_page: Cell::default(),
            notices: RefCell::default(),
            linking: RefCell::default(),
            pairing: RefCell::default(),
            attempt: Cell::default(),
        });
        let followed = inner.linked().into_iter().map(|id| (id.clone(), inner.follow(&id))).collect();
        *inner.standing.borrow_mut() = followed;
        Self { inner }
    }

    /// The machines, each with the last sessions known of it (hello.machines).
    pub fn list(&self) -> Vec<MachineKnown> {
        let known = |machine: Machine| {
            let sessions = self.inner.standing.borrow().get(&machine.id).map(|standing| standing.known.borrow().sessions.clone()).unwrap_or_default();
            MachineKnown { info: self.inner.info(machine), sessions }
        };
        self.inner.options.machines.list().into_iter().map(known).collect()
    }

    /// A session of a machine as its notifications name it; None when no machine has it.
    pub fn session(&self, session_id: &str) -> Option<SessionInfo> {
        let standing = self.inner.standing.borrow();
        let (id, session) = standing.iter().find_map(|(id, standing)| Some((id, standing.known.borrow().session(session_id)?.clone())))?;
        Some(self.inner.named(id, session))
    }

    /// Starts a session on a machine for an agent of this computer, or says why not; `wait`: [`START`], but for the tests.
    /// It is asked at once, whether or not what is returned is waited for yet.
    pub fn start(&self, id: &str, options: SessionOptions, wait: Duration) -> impl Future<Output = Result<SessionInfo, String>> + use<> {
        let name = self.inner.options.machines.get(id).map(|machine| machine.name).unwrap_or_default();
        let reference = random_id();
        let asked = match self.inner.standing.borrow().get(id) {
            Some(standing) if standing.link.state() == MachineState::Online => {
                let (starting, started) = oneshot::channel();
                standing.known.borrow_mut().starting.insert(reference.clone(), starting);
                let options = SessionOptions { r#ref: Some(reference.clone()), ..options };
                if standing.link.send(&ClientMessage::Create { options: Box::new(options), machine: None }) {
                    Ok((started, standing.known.clone()))
                } else {
                    standing.known.borrow_mut().starting.remove(&reference);
                    Err((st().machines.not_there)(&name))
                }
            }
            _ => Err((st().machines.offline)(&name)),
        };
        async move {
            let (started, known) = asked?;
            let outcome = timeout(wait, started).await;
            known.borrow_mut().starting.remove(&reference);
            match outcome {
                Ok(Ok(outcome)) => outcome,
                // the machine was removed meanwhile
                Ok(Err(_)) => Err((st().machines.not_there)(&name)),
                Err(_) => Err((st().machines.start_unknown)(&name)),
            }
        }
    }

    pub fn message(&self) -> ServerMessage {
        let machines = self.inner.options.machines.list().into_iter().map(|machine| self.inner.info(machine)).collect();
        ServerMessage { message: OwnMessage::Machines { machines, linking: self.inner.linking.borrow().clone() }, machine: None }
    }

    /// Links the machine that printed `address`, saying the digits to compare, or why not (`linking` of `message()`). It
    /// goes on by itself, whether or not what is returned is waited for.
    pub fn link(&self, address: &str) -> impl Future<Output = ()> + use<> {
        let inner = self.inner.clone();
        inner.give_up_pairing();
        let attempt = inner.attempt.get();
        inner.tell(attempt, Some(MachineLinking { code: None, error: None }));
        let (relays, address) = (inner.clone(), address.to_owned());
        let task = spawn_local(async move {
            let RelayOptions { machines, name, dial, poll, .. } = &relays.options;
            let on_code = |code: &str| relays.tell(attempt, Some(MachineLinking { code: Some(code.to_owned()), error: None }));
            match machines.pair(PairOptions { link: &address, name, on_code: &on_code, dial: &**dial, poll: *poll }).await {
                Ok(_) => {
                    relays.tell(attempt, None);
                    relays.sync();
                }
                Err(error) => relays.tell(attempt, Some(MachineLinking { code: None, error: Some(error) })),
            }
        });
        *inner.pairing.borrow_mut() = Some(task.abort_handle());
        async move {
            // an error: given up
            let _ = task.await;
        }
    }

    pub fn cancel(&self) {
        self.inner.give_up_pairing();
        *self.inner.linking.borrow_mut() = None;
        (self.inner.options.on_change)();
    }

    pub fn rename(&self, id: &str, name: &str) -> io::Result<()> {
        if self.inner.options.machines.rename(id, name)? {
            (self.inner.options.on_change)();
        }
        Ok(())
    }

    /// The machine forgets this computer while it is still there to be told, then its key goes and every link closes. An
    /// error: it is gone from here, but the file could not be saved.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        if let Some(standing) = self.inner.standing.borrow().get(id) {
            standing.link.unlink();
        }
        let removed = self.inner.options.machines.remove(id);
        if !matches!(removed, Ok(false)) {
            self.inner.sync();
        }
        removed.map(drop)
    }

    pub fn retry(&self, id: &str) {
        if let Some(standing) = self.inner.standing.borrow().get(id) {
            standing.link.retry();
        }
        for link in self.inner.pages.borrow().values().filter_map(|page| page.links.get(id)) {
            link.retry();
        }
    }

    /// A page just opened: its own link to each machine, what they say sent with `send`.
    pub fn page(&self, send: impl Fn(ServerMessage) + 'static) -> PageRelay {
        let send: ToPage = Rc::new(send);
        let links = self.inner.linked().into_iter().map(|id| (id.clone(), self.inner.open_for(&id, &send))).collect();
        let page = self.inner.last_page.get() + 1;
        self.inner.last_page.set(page);
        self.inner.pages.borrow_mut().insert(page, Page { send: send.clone(), links });
        PageRelay { relays: Rc::downgrade(&self.inner), page, send }
    }

    pub fn close(&self) {
        self.inner.give_up_pairing();
        let closed = (self.inner.standing.take(), self.inner.pages.take());
        drop(closed);
    }
}
