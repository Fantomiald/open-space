//! Going back in the sessions of the list: the checkpoints of their files, rewind and its undo, retry and the versions of
//! an answer, fork, and the accounts whose sign-in was refused.

use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

use shared::lists::cuts::{is_ask, visible_events};
use shared::types::{AgentsPlace, ConversationPlace, Handoff, LoggedEvent, Num, OfficeEvent, ProviderCapability, Record, SessionInfo};
use tokio::task::spawn_local;

use super::SessionManager;
use crate::agents::specs::limit_question::random_id;
use crate::files::guard::attachments::{attachments_folder, kept_image};
use crate::i18n::st;
use crate::sessions::checkpoints::{
    CHECKPOINT_LIMIT, Failure, Guard, Restored, TRACKED_TOTAL_LIMIT, drop_checkpoints, preview_checkpoint, repository_of, restore_checkpoint, take_checkpoint,
};
use crate::sessions::session::Session;
use crate::sessions::store::conversations::message_before;

const TRACKED_MEGABYTES: f64 = (TRACKED_TOTAL_LIMIT / 1024 / 1024) as f64;

/// What a rewind would take back: how many messages (0, and why: it cannot be done), and the files it would change
/// (None, and why: they stay).
#[derive(Debug, Clone, PartialEq)]
pub struct RewindPreview {
    pub exchanges: usize,
    pub files: Option<Vec<String>>,
    pub why: Option<String>,
}

/// Where a session goes on from to be before one of its messages.
struct Point {
    place: ConversationPlace,
    /// the message
    ask: LoggedEvent,
    /// how many messages are taken back with it
    exchanges: usize,
    /// the checkpoint of its files as they were then
    checkpoint: Option<u64>,
    /// the thread up to there
    earlier: Vec<LoggedEvent>,
}

/// Why the files were not brought back, for the user.
fn why_not(failure: Failure) -> String {
    let words = &st().checkpoints;
    match failure {
        Failure::Interrupted { why, .. } => (words.interrupted)(&why),
        Failure::TooBig => (words.too_big)(TRACKED_MEGABYTES),
        Failure::Blocked(paths) => (words.not_kept)(&paths[..paths.len().min(3)], paths.len() as f64),
        Failure::Gone => words.gone.to_owned(),
        Failure::Elsewhere => words.elsewhere.to_owned(),
        Failure::NotRepository => words.not_repo.to_owned(),
        Failure::Off => words.off.to_owned(),
        Failure::Said(why) => (words.failed)(&why),
    }
}

/// Whether a session goes back by telling the thread kept again rather than in its own conversation: no agent goes back
/// in its own, and Claude Code's holds nothing of what an agent did.
fn told_again(info: &SessionInfo, visible: &[LoggedEvent]) -> bool {
    let by_agent = |logged: &LoggedEvent| matches!(&logged.ev, OfficeEvent::Say { provider: Some(_), .. } | OfficeEvent::Report { provider: Some(_), .. });
    info.provider.is_some() || info.pending_handoff.is_some() || visible.iter().any(by_agent)
}

/// A new conversation for every provider of the session, the next message carrying the thread when there is one.
fn place_told_again(info: &SessionInfo, thread: bool) -> ConversationPlace {
    let from = info.provider.clone().unwrap_or_else(|| "claude".to_owned());
    let handoff = thread.then_some(Handoff { from, since: None });
    ConversationPlace { conversation_id: Some(random_id()), fork_of: None, fork_at: None, resumable: false, agents: Some(AgentsPlace { handoff, ..AgentsPlace::default() }) }
}

impl SessionManager {
    /// Whether git may run for a session's checkpoints: its folder trusted, and no restriction of a trigger on it.
    fn checkpoints_allowed(&self, info: &SessionInfo) -> bool {
        info.untrusted != Some(true) && self.session_trusted(info) && info.restrict.is_none()
    }

    /// Where checkpoints are never kept: a repository that is the home folder, or that holds Snowkite's data folder.
    fn checkpoint_guard(&self) -> Guard {
        Guard { home: Some(self.deps.home()), data_dir: Some(self.deps.config().data_dir.clone()) }
    }

    /// The highest checkpoint number a session's thread names: one switched off then resumed goes on past its old ones.
    async fn last_checkpoint(&self, id: &str) -> u64 {
        let events = self.read_log(id, 0.0).await.events;
        events.iter().filter_map(|logged| if let OfficeEvent::Checkpoint { n, .. } = logged.ev { Some(n.0 as u64) } else { None }).max().unwrap_or(0)
    }

    /// Keeps what a session's repository holds at the end of turn `turn`, and says so in its thread; nothing for a folder
    /// outside git, nor for a session whose folder is not trusted or that runs restricted (git would read a repository
    /// config that may run code), nor when the settings turn them off. One left out because the modified files are too big
    /// is said in the thread; one that fails is only logged: the turn is not the worse for it.
    pub async fn checkpoint(&self, id: &str, turn: f64) {
        let Some(session) = self.get(id) else { return };
        let info = session.snapshot();
        if !self.deps.keep_checkpoints() || !self.checkpoints_allowed(&info) {
            return;
        }
        let cwd = info.cwd;
        let guard = self.checkpoint_guard();
        let taken = self.checkpoints.run(id, take_checkpoint(Path::new(&cwd), id, CHECKPOINT_LIMIT, &guard, self.last_checkpoint(id))).await;
        // gone, moved or stopping meanwhile: nothing is said of it
        let here = !self.stopping() && self.get(id).is_some_and(|other| Rc::ptr_eq(&other, &session)) && session.snapshot().cwd == cwd;
        match taken {
            Ok(taken) => {
                self.state.borrow_mut().too_big.remove(id);
                if let Some(taken) = taken.filter(|_| here) {
                    let ev = OfficeEvent::Checkpoint { n: Num(taken.number as f64), turn: Num(turn), files: Num(taken.files as f64), undo: None };
                    session.record_checkpoint(ev, taken.oldest);
                }
            }
            Err(Failure::TooBig) => {
                if here && !self.state.borrow().too_big.contains(id) {
                    session.announce(OfficeEvent::Note { text: (st().checkpoints.too_big_to_keep)(TRACKED_MEGABYTES) });
                }
                self.state.borrow_mut().too_big.insert(id.to_owned());
            }
            Err(failure) => self.deps.log(&format!("cannot keep a checkpoint of {}: {}", session.snapshot().name, why_not(failure))),
        }
    }

    /// The names of the other sessions at work in the same repository as `cwd`, or that worked in it since `since`.
    async fn worked_in_repository(&self, id: &str, cwd: &str, since: f64) -> Vec<String> {
        let Some(top) = repository_of(Path::new(cwd)).await else { return Vec::new() };
        let mut names = Vec::new();
        for session in self.all() {
            let other = session.snapshot();
            if other.id == id || !Path::new(&other.cwd).starts_with(&top) {
                continue;
            }
            let log = self.state.borrow().logs.get(&other.id).cloned();
            let turn = |logged: &LoggedEvent| logged.at.0 > since && matches!(logged.ev, OfficeEvent::Start { .. } | OfficeEvent::End { .. });
            let worked = session.busy() || session.is_preparing() || log.is_some_and(|log| log.in_memory().iter().any(turn));
            if worked && repository_of(Path::new(&other.cwd)).await.as_ref() == Some(&top) {
                names.push(other.name);
            }
        }
        names
    }

    /// The turn of a checkpoint the files may come back to now; says why when they may not.
    async fn files_from(&self, id: &str, checkpoint: u64) -> Result<Num, String> {
        let info = self.session(id)?.snapshot();
        if !self.checkpoints_allowed(&info) {
            return Err(st().checkpoints.off.to_owned());
        }
        let events = self.read_log(id, 0.0).await.events;
        let kept = events.iter().rev().find_map(|logged| match logged.ev {
            OfficeEvent::Checkpoint { n, turn, .. } if n.0 as u64 == checkpoint => Some((turn, logged.at.0)),
            _ => None,
        });
        let (turn, at) = kept.ok_or_else(|| st().checkpoints.gone.to_owned())?;
        let sharing = self.worked_in_repository(id, &info.cwd, at).await;
        if sharing.is_empty() { Ok(turn) } else { Err((st().checkpoints.shared)(&sharing)) }
    }

    async fn restore(&self, id: &str, cwd: &str, checkpoint: u64) -> Result<Restored, Failure> {
        let guard = self.checkpoint_guard();
        self.checkpoints.run(id, restore_checkpoint(Path::new(cwd), id, checkpoint, CHECKPOINT_LIMIT, &guard)).await
    }

    /// Brings a session's files back to its checkpoint `checkpoint` (the state just before is kept as a new one, to come
    /// back to it, even when the return fails halfway): that one's number, and how many files changed.
    async fn restore_files(&self, id: &str, checkpoint: u64) -> Result<(u64, u64), String> {
        let session = self.session(id)?;
        let info = session.snapshot();
        let turn = self.files_from(id, checkpoint).await?;
        let say = |restored: &Restored| {
            // switched off while its files came back: nothing more is told of it
            if !self.lists(&session) {
                return;
            }
            let Restored { before, files } = *restored;
            let ev = OfficeEvent::Checkpoint { n: Num(before.number as f64), turn: info.turns, files: Num(files as f64), undo: Some(turn) };
            session.record_checkpoint(ev, before.oldest);
        };
        match self.restore(id, &info.cwd, checkpoint).await {
            Ok(restored) => {
                say(&restored);
                Ok((restored.before.number, restored.files))
            }
            Err(Failure::Interrupted { restored, why }) => {
                say(&restored);
                let Ok(back) = self.restore(id, &info.cwd, restored.before.number).await else { return Err(why_not(Failure::Interrupted { restored, why })) };
                say(&back);
                Err((st().checkpoints.undone)(&why))
            }
            Err(failure) => Err(why_not(failure)),
        }
    }

    async fn point_before(&self, id: &str, before: f64) -> Result<Point, String> {
        let info = self.session(id)?.snapshot();
        let visible = visible_events(&self.read_log(id, 0.0).await.events);
        let at = visible.iter().position(|logged| logged.seq.0 == before && is_ask(logged)).ok_or_else(|| st().rewind.gone.to_owned())?;
        let place = if told_again(&info, &visible) { place_told_again(&info, at > 0) } else { self.place_before(&info, &visible, at).await? };
        let earlier = &visible[..at];
        let last_end = earlier.iter().rposition(|logged| matches!(logged.ev, OfficeEvent::End { .. }));
        // no turn of its own came before: the state of the files when it started
        let first = last_end.is_none_or(|end| earlier[end..].iter().any(|logged| matches!(logged.ev, OfficeEvent::Forked { .. })));
        let number = |logged: &LoggedEvent| match logged.ev {
            OfficeEvent::Checkpoint { n, turn, undo: None, .. } if !first || turn.0 == 0.0 => Some(n.0 as u64),
            _ => None,
        };
        let checkpoint = if first { visible.iter().find_map(number) } else { earlier[last_end.unwrap_or(0)..].iter().find_map(number) };
        Ok(Point { place, ask: visible[at].clone(), exchanges: visible[at..].iter().filter(|logged| is_ask(logged)).count(), checkpoint, earlier: visible[..at].to_vec() })
    }

    /// Where Claude Code's own conversation goes on from to be before the message at `at` of the thread.
    async fn place_before(&self, info: &SessionInfo, visible: &[LoggedEvent], at: usize) -> Result<ConversationPlace, String> {
        let restarts = |logged: &LoggedEvent| matches!(logged.ev, OfficeEvent::Cleared | OfficeEvent::Compact { .. });
        if visible[at..].iter().any(restarts) {
            return Err(st().rewind.compacted.to_owned());
        }
        let since = visible[..at].iter().rposition(restarts).map_or(0, |restart| restart + 1);
        let asks: Vec<&LoggedEvent> = visible[since..].iter().filter(|logged| is_ask(logged)).collect();
        let index = asks.iter().position(|logged| logged.seq == visible[at].seq).unwrap_or(0);
        let texts = asks.iter().map(|logged| if let OfficeEvent::Start { text, .. } = &logged.ev { text.clone() } else { String::new() }).collect();
        let source = info.fork_of.clone().or_else(|| info.conversation_id.clone()).unwrap_or_else(|| info.id.clone());
        let found = message_before(info.cwd.clone(), source.clone(), texts, index, info.fork_at.clone(), self.deps.home()).await;
        let fork_at = found.ok_or_else(|| st().rewind.not_found.to_owned())?;
        Ok(ConversationPlace { conversation_id: Some(random_id()), fork_of: fork_at.is_some().then_some(source), fork_at, resumable: false, agents: None })
    }

    /// The session, held while its place in its conversations changes: what is sent meanwhile waits in the queue.
    fn hold_still(&self, id: &str) -> Result<Rc<Session>, String> {
        let session = self.session(id)?;
        self.require_can(id, &ProviderCapability::Duplicate)?;
        let info = session.snapshot();
        if info.team.is_some() {
            return Err(st().rewind.team.to_owned());
        }
        if !session.restorable() {
            return Err((st().checkpoints.working)(&info.name));
        }
        session.hold();
        Ok(session)
    }

    /// Held by hold_still: the queue leaves. A session forgotten or closed meanwhile stays as it is.
    fn let_go(&self, session: &Rc<Session>) {
        if self.still_there(session) {
            session.finish_preparing(true);
            self.save();
        }
    }

    /// Whether the list still has it: not switched off meanwhile.
    fn lists(&self, session: &Session) -> bool {
        self.get(&session.id()).is_some_and(|other| std::ptr::eq(Rc::as_ptr(&other), session))
    }

    /// Whether what was asked of it goes on: still in the list, the server not stopping.
    fn still_there(&self, session: &Session) -> bool {
        !self.stopping() && self.lists(session)
    }

    pub async fn preview_rewind(&self, id: &str, before: f64) -> Result<RewindPreview, String> {
        let cwd = self.session(id)?.snapshot().cwd;
        let point = match self.point_before(id, before).await {
            Ok(point) => point,
            Err(why) => return Ok(RewindPreview { exchanges: 0, files: None, why: Some(why) }),
        };
        let kept = |why: String| RewindPreview { exchanges: point.exchanges, files: None, why: Some(why) };
        let Some(checkpoint) = point.checkpoint else { return Ok(kept(st().rewind.no_files.to_owned())) };
        if let Err(why) = self.files_from(id, checkpoint).await {
            return Ok(kept(why));
        }
        let guard = self.checkpoint_guard();
        match self.checkpoints.run(id, preview_checkpoint(Path::new(&cwd), id, checkpoint, &guard)).await {
            Ok(files) => Ok(RewindPreview { exchanges: point.exchanges, files: Some(files), why: None }),
            Err(failure) => Ok(kept(why_not(failure))),
        }
    }

    /// Back before the message `before`, in a conversation of its own: the one it leaves stays whole, for undo_rewind.
    pub async fn rewind(&self, id: &str, before: f64, files: bool) -> Result<(), String> {
        let session = self.hold_still(id)?;
        let done = async {
            let point = self.point_before(id, before).await?;
            let restored = match point.checkpoint {
                Some(checkpoint) if files => Some(self.restore_files(id, checkpoint).await?),
                None if files => return Err(st().rewind.no_files.to_owned()),
                _ => None,
            };
            session.stop_for_move(st().sessions.stopped.rewound).await;
            if self.still_there(&session) {
                session.go_back(before, point.place, point.exchanges, restored);
            }
            Ok(())
        }
        .await;
        self.let_go(&session);
        done
    }

    pub async fn undo_rewind(&self, id: &str) -> Result<(), String> {
        let session = self.hold_still(id)?;
        let done = async {
            let rewound = session.snapshot().rewound.ok_or_else(|| st().rewind.gone.to_owned())?;
            if let Some(checkpoint) = rewound.checkpoint {
                self.restore_files(id, checkpoint.0 as u64).await?;
            }
            session.stop_for_move(st().sessions.stopped.rewound).await;
            if self.still_there(&session) {
                session.undo_back();
            }
            Ok(())
        }
        .await;
        self.let_go(&session);
        done
    }

    /// The files as they were at `checkpoint` when they can be; else the thread says why they stay.
    async fn files_if_possible(&self, session: &Session, checkpoint: Option<u64>) -> Option<u64> {
        match self.restore_files(&session.id(), checkpoint?).await {
            Ok((before, _)) => Some(before),
            Err(why) => {
                session.announce(OfficeEvent::Note { text: (st().rewind.files_stay)(&why) });
                None
            }
        }
    }

    /// The last message asked again, on `model` when given.
    pub async fn retry(&self, id: &str, model: Option<&str>) -> Result<(), String> {
        let session = self.hold_still(id)?;
        let done = async {
            let visible = visible_events(&self.read_log(id, 0.0).await.events);
            let last = visible.iter().rev().find(|logged| is_ask(logged)).ok_or_else(|| st().rewind.gone.to_owned())?;
            let point = self.point_before(id, last.seq.0).await?;
            let restored = self.files_if_possible(&session, point.checkpoint).await;
            session.stop_for_move(st().sessions.stopped.rewound).await;
            if !self.still_there(&session) {
                return Ok(());
            }
            let folder = attachments_folder(&self.deps.config().data_dir);
            let images = match &point.ask.ev {
                OfficeEvent::Start { images: Some(names), .. } => names.iter().filter_map(|name| kept_image(&folder, name)).collect(),
                _ => Vec::new(),
            };
            let model = model.map_or_else(|| session.snapshot().model, str::to_owned);
            session.ask_again(&point.ask, point.place, images, restored, &model)
        }
        .await;
        self.let_go(&session);
        done
    }

    pub async fn show_version(&self, id: &str, version: usize) -> Result<(), String> {
        let session = self.hold_still(id)?;
        let done = async {
            let Some(versions) = session.snapshot().versions else { return };
            let Some(target) = versions.list.get(version).filter(|_| version != versions.shown.0 as usize) else { return };
            let restored = self.files_if_possible(&session, target.checkpoint.map(|number| number.0 as u64)).await;
            session.stop_for_move(st().sessions.stopped.rewound).await;
            if self.still_there(&session) {
                session.show_version(version, restored);
            }
        }
        .await;
        self.let_go(&session);
        Ok(done)
    }

    /// Like `duplicate`, from before the message `before` (None: from now), its thread up to there copied.
    pub async fn fork(&self, id: &str, before: Option<f64>, recheck: bool) -> Result<SessionInfo, String> {
        let info = self.session(id)?.snapshot();
        if info.team.is_some() {
            return Err(st().rewind.team.to_owned());
        }
        let (place, events) = match before {
            Some(before) => {
                let point = self.point_before(id, before).await?;
                (point.place, point.earlier)
            }
            None => self.whole_thread(&info).await,
        };
        self.copy_of(id, None, recheck, Some((place, events))).await
    }

    /// Where a copy of a session goes on from now, and its thread: from a copy of its own conversation, when what it runs
    /// on holds the whole thread there.
    pub(crate) async fn whole_thread(&self, info: &SessionInfo) -> (ConversationPlace, Vec<LoggedEvent>) {
        let events = visible_events(&self.read_log(&info.id, 0.0).await.events);
        let own = info.provider.as_ref().and_then(|provider| Some((provider, info.provider_conversations.as_ref()?.get(provider).filter(|id| !id.is_empty())?)));
        let place = match (own, &info.provider, &info.pending_handoff) {
            (Some((provider, conversation)), _, None) => {
                let conversations: Record<String> = [(provider.clone(), conversation.clone())].into_iter().collect();
                let agents = AgentsPlace { conversations: Some(conversations), ..AgentsPlace::default() };
                ConversationPlace { conversation_id: None, fork_of: None, fork_at: None, resumable: false, agents: Some(agents) }
            }
            (None, None, None) => {
                let fork_of = info.fork_of.clone().or_else(|| info.conversation_id.clone()).unwrap_or_else(|| info.id.clone());
                ConversationPlace { conversation_id: None, fork_of: Some(fork_of), fork_at: info.fork_at.clone(), resumable: false, agents: None }
            }
            _ => place_told_again(info, !events.is_empty()),
        };
        (place, events)
    }

    /// What the user asked in the conversation as it stands, each with the `seq` a fork or a rewind names it by.
    pub async fn messages_of(&self, id: &str) -> Vec<(f64, f64, String)> {
        let visible = visible_events(&self.read_log(id, 0.0).await.events);
        visible
            .into_iter()
            .filter(is_ask)
            .filter_map(|logged| {
                let OfficeEvent::Start { text, sender, .. } = logged.ev else { return None };
                let signed = sender.map_or_else(String::new, |sender| (st().prompt.from_session)(&sender.name, &sender.id));
                Some((logged.seq.0, logged.at.0, signed + &text))
            })
            .collect()
    }

    pub fn mark_unread(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.mark_unread();
        }
    }

    /// The accounts whose sign-in Claude refused: `claude auth status` still says signed in, only a session's turn tells.
    pub fn signed_out_accounts(&self) -> HashSet<String> {
        self.state.borrow().refused_accounts.clone()
    }

    pub(crate) fn sign_in_refused(&self, account: &str) {
        if self.state.borrow_mut().refused_accounts.insert(account.to_owned()) {
            self.deps.on_sign_in_changed();
        }
    }

    /// An account's sign-in works (signed in again, or an answer came on it): the sessions it had stopped go on.
    pub fn account_signed_in(&self, account: &str) {
        if !self.state.borrow_mut().refused_accounts.remove(account) {
            return;
        }
        for session in self.all() {
            if session.snapshot().signed_out && self.account_of(&session.id()) == account {
                session.signed_in_again();
            }
        }
        self.deps.on_sign_in_changed();
    }

    /// The checkpoints of a session going for good: their commits go with git's next gc.
    pub(crate) fn drop_checkpoints_of(&self, info: SessionInfo) {
        self.state.borrow_mut().too_big.remove(&info.id);
        let repository = info.worktree.map_or(info.cwd, |worktree| worktree.main_root);
        let manager = self.rc();
        spawn_local(async move {
            if let Err(failure) = manager.checkpoints.run(&info.id, drop_checkpoints(Path::new(&repository), &info.id)).await {
                manager.deps.log(&format!("cannot drop the checkpoints of {}: {}", info.name, why_not(failure)));
            }
        });
    }
}
