//! Turns, permissions, process.

mod back;
mod deliver;
mod events;
mod lifecycle;
mod queue;
mod requests;
mod steer;
#[cfg(test)]
pub(crate) mod tests;
mod turn;

use std::rc::Rc;
use std::time::Duration;

use shared::types::{AccountsBrowser, ContextFill, Num, OfficeEvent, OwnMessage, PermissionPrompt, ServerMessage, SessionCache, SessionInfo, SessionState, WorkerInfo};
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::sleep;

use super::{Session, Timer};
use crate::claude::process::ProcessHandle;
use crate::i18n::st;
use crate::sessions::store::state::{MachineInput, reduce};

/// A process is at work on a turn.
fn is_busy(state: &SessionState) -> bool {
    matches!(state, SessionState::Starting | SessionState::Work | SessionState::Perm)
}

impl Session {
    pub fn id(&self) -> String {
        self.get().info.id.clone()
    }

    /// The id a page gave the request that made it, told back from now on.
    pub fn asked_by(&self, reference: &str) {
        self.set().info.r#ref = Some(reference.to_owned());
        self.publish();
    }

    /// Its process, when it is alive.
    pub(crate) fn live(&self) -> Option<Rc<dyn ProcessHandle>> {
        let process = self.get().process.clone();
        process.filter(|process| process.alive())
    }

    pub fn alive(&self) -> bool {
        self.live().is_some()
    }

    pub fn pid(&self) -> Option<u32> {
        self.live()?.pid()
    }

    pub fn state(&self) -> SessionState {
        self.get().info.state.clone()
    }

    /// True when a SendMessage address ("uds:/tmp/…" or the path alone) is this session's live process.
    pub fn answers_at(&self, address: &str) -> bool {
        let socket = self.get().socket.clone();
        !socket.is_empty() && self.alive() && address.strip_prefix("uds:").unwrap_or(address) == socket
    }

    pub fn snapshot(&self) -> SessionInfo {
        let secrets = self.deps.secret_names().unwrap_or_default();
        let inherited = self.deps.inherited_secrets();
        let last_seq = self.deps.log().last_seq();
        let inner = self.get();
        let mut info = inner.info.clone();
        info.permissions = inner.requests.iter().map(|(_, request)| request.prompt.clone()).collect::<Vec<PermissionPrompt>>();
        info.last_seq = Num(last_seq);
        info.checkout = inner.checkout.clone().filter(|_| info.worktree.is_none());
        info.remote = inner.remote.clone();
        info.chrome = inner.chrome.clone();
        info.suggestion = inner.suggestion.clone().filter(|suggestion| !suggestion.is_empty());
        info.secrets = (!secrets.is_empty()).then_some(secrets);
        info.inherited_secrets = (!inherited.is_empty()).then_some(inherited);
        info
    }

    pub(crate) fn now(&self) -> f64 {
        self.deps.now()
    }

    pub(crate) fn tell(&self, message: OwnMessage) {
        self.deps.broadcast(ServerMessage { message, machine: None });
    }

    pub(crate) fn publish(&self) {
        self.tell(OwnMessage::Session { session: Box::new(self.snapshot()) });
        self.deps.persist();
    }

    /// Records an event in the log and sends it to the clients.
    pub(crate) fn record(&self, ev: OfficeEvent) {
        let logged = self.deps.log().append(self.now(), ev);
        self.tell(OwnMessage::Ev { session_id: self.id(), seq: logged.seq, at: logged.at, ev: logged.ev });
    }

    pub(crate) fn note(&self, text: impl Into<String>) {
        self.record(OfficeEvent::Note { text: text.into() });
    }

    pub(crate) fn apply(&self, input: MachineInput, reason: Option<String>) {
        let next = reduce(&self.get().context, input);
        let changed = next != self.get().context;
        self.set().context = next.clone();
        if changed {
            let now = self.now();
            {
                // since when it works: a permission or a question on the way does not start it again
                let mut inner = self.set();
                if !is_busy(&next) {
                    inner.info.busy_since = None;
                } else if !is_busy(&inner.info.state) {
                    inner.info.busy_since = Some(Num(now));
                    if inner.auto_compaction.is_none() {
                        inner.info.run_end = None;
                    }
                }
                inner.info.state = next.clone();
                inner.info.state_since = Num(now);
            }
            self.refresh_branch();
            self.record(OfficeEvent::State { state: next.clone(), reason });
        }
        self.publish();
        if changed && !is_busy(&next) {
            self.deps.on_rest();
        }
        if changed && next == SessionState::Error {
            self.deps.on_attention(shared::types::AttentionKind::Error, &self.snapshot());
        }
    }

    /// True while a turn runs: a message sent now waits in the queue until the turn ends.
    pub(crate) fn busy(&self) -> bool {
        self.alive() && is_busy(&self.get().context)
    }

    /// True while the usage limit pauses it: what is sent waits in the queue until the pause is over.
    pub fn paused(&self) -> bool {
        self.get().info.paused_until.is_some()
    }

    /// The provider it runs on: "claude" or an agent's id.
    pub(crate) fn provider_id(&self) -> String {
        self.get().info.provider.as_ref().map_or("claude", |provider| provider.as_str()).to_owned()
    }

    /// The last event of the thread a provider has seen, while it still holds its own conversation: an agent that lost it
    /// (dropped after a key file, or not kept through a restart) starts a new one and is told the whole thread (None).
    pub(crate) fn seen_by(&self, provider: &str) -> Option<f64> {
        let inner = self.get();
        let seen = inner.info.provider_seen.as_ref()?.get(provider)?.0;
        let kept = provider == "claude" || inner.info.provider_conversations.as_ref().and_then(|kept| kept.get(provider)).is_some_and(|id| !id.is_empty());
        kept.then_some(seen)
    }

    /// The Claude Code conversation the session goes on with (a new one after /clear).
    pub fn conversation_id(&self) -> String {
        let inner = self.get();
        inner.info.conversation_id.clone().unwrap_or_else(|| inner.info.id.clone())
    }

    /// Puts the last exchanges of a resumed conversation in the thread, under a note, so the user sees where it was.
    /// `exchanges`: whether the user wrote it, and the text.
    pub fn show_history(&self, title: &str, exchanges: &[(bool, String)]) {
        let words = &st().sessions;
        self.note(if exchanges.is_empty() { (words.resumed)(title) } else { (words.resumed_with_history)(title) });
        for (by_user, text) in exchanges {
            self.record(if *by_user {
                OfficeEvent::Start { text: text.clone(), images: None, files: None, handoff: false, quiet: false, sender: None, steered: false }
            } else {
                OfficeEvent::Say { who: "chef".to_owned(), text: text.clone(), provider: None, renamed: None, relay: None }
            });
        }
        self.note(words.next_message_continues);
    }

    /// A note of Snowkite in the thread, the news of its branch, or what a worker it delegated to does: in the thread,
    /// but neither a sub-agent nor activity of its own.
    pub fn announce(&self, ev: OfficeEvent) {
        self.record(ev);
    }

    /// The workers at work for it now.
    pub fn set_workers(&self, list: Vec<WorkerInfo>) {
        self.set().info.workers = (!list.is_empty()).then_some(list);
        self.publish();
    }

    /// A context use found on disk, kept unless the session reported one meanwhile.
    pub fn recall_context(&self, context: ContextFill) {
        if self.get().info.context.is_some() {
            return;
        }
        self.set().info.context = Some(context);
        self.publish();
    }

    /// The prompt cache found at the end of its conversation on disk, kept unless the session reported an answer meanwhile.
    pub fn recall_cache(&self, cache: SessionCache) {
        if self.get().info.cache.is_some() {
            return;
        }
        self.set().info.cache = Some(cache);
        self.publish();
    }

    /// The browser of the user's accounts it uses, whatever the setting; None: the setting's.
    pub fn set_accounts_browser(&self, browser: Option<AccountsBrowser>) {
        self.set().info.accounts_browser = browser;
        self.publish();
    }

    /// The Claude account it runs on from its next launch; None: the main one. `chosen`: the user picked it by hand.
    pub fn set_account(&self, account: Option<String>, chosen: bool) {
        {
            let mut inner = self.set();
            if account != inner.info.account {
                inner.info.signed_out = false;
                inner.switch_wait_said = false;
            }
            inner.info.account = account;
            inner.info.account_chosen = chosen;
        }
        self.publish();
    }

    /// The user saw it up to `seq` on one of their screens: never back (another screen saw further), never past the last
    /// event.
    pub fn mark_seen(&self, seq: f64) {
        let seen = seq.min(self.deps.log().last_seq());
        let before = self.get().info.seen_seq.map_or(0.0, |num| num.0);
        if seen <= before && !self.get().info.unread {
            return;
        }
        {
            let mut inner = self.set();
            inner.info.seen_seq = Some(Num(seen.max(before))).filter(|seen| seen.0 > 0.0);
            inner.info.unread = false;
        }
        self.publish();
    }

    /// The name shown: its title once it is no draft, else its name.
    pub fn shown_name(&self) -> String {
        let inner = self.get();
        let title = inner.info.title.as_ref().filter(|title| !inner.info.title_draft && !title.is_empty());
        title.unwrap_or(&inner.info.name).clone()
    }

    /// Its title, even a draft, else its name.
    pub fn title_shown(&self) -> String {
        let inner = self.get();
        inner.info.title.as_ref().filter(|title| !title.is_empty()).unwrap_or(&inner.info.name).clone()
    }

    pub(crate) fn launch_name(&self) -> String {
        let shown = self.shown_name();
        if self.deps.name_taken(&shown) { self.get().info.name.clone() } else { shown }
    }

    /// The name its live process was given.
    pub fn live_name(&self) -> Option<String> {
        self.alive().then(|| self.get().launched_name.clone())
    }

    pub fn address_name(&self) -> String {
        self.live_name().unwrap_or_else(|| self.launch_name())
    }

    /// address_name when it is not the session's name; never in snapshot(), which address_name reads the other sessions by.
    pub fn other_address(&self) -> Option<String> {
        let address = self.address_name();
        (address != self.get().info.name).then_some(address)
    }

    pub(crate) fn learn_repo(&self, find: impl FnOnce() -> Option<shared::types::CodeRepo>) {
        if self.get().info.repo.is_some() {
            return;
        }
        let Some(repo) = find() else { return };
        self.set().info.repo = Some(repo);
        self.publish();
    }

    fn refresh_branch(&self) {
        let Some(mut repo) = self.get().info.repo.clone() else { return };
        let Some(branch) = self.deps.branch_at(&repo.root).filter(|branch| !branch.is_empty()) else { return };
        if repo.branch.as_deref() != Some(branch.as_str()) {
            repo.branch = Some(branch);
            self.set().info.repo = Some(repo);
        }
    }

    /// Runs `then` in `ms`, unless the session is gone by then. The task goes on whether the handle is kept or not.
    pub(crate) fn after(&self, ms: u64, then: impl FnOnce(Rc<Self>) + 'static) -> JoinHandle<()> {
        let session = self.this.clone();
        spawn_local(async move {
            sleep(Duration::from_millis(ms)).await;
            if let Some(session) = session.upgrade() {
                then(session);
            }
        })
    }

    /// `after`, taken back when the timer is dropped.
    pub(crate) fn timer(&self, ms: u64, then: impl FnOnce(Rc<Self>) + 'static) -> Timer {
        Timer(self.after(ms, then).abort_handle())
    }
}
