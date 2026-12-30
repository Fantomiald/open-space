//! Going back in the thread: the checkpoints kept, a rewind and its undo, the answers asked again, the unread mark, and a
//! refused sign-in that works again.

use shared::types::{AgentsPlace, AnswerVersion, AnswerVersions, ConversationPlace, CutReason, ImageUpload, LoggedEvent, Num, OfficeEvent, QueuedMessage, Rewound};

use crate::agents::specs::limit_question::random_id;
use crate::i18n::st;
use crate::sessions::session::relay::switchable;
use crate::sessions::session::{Author, Session};

/// The conversations a session left that are kept, so that they are not offered to be resumed.
const MAX_LEFT: usize = 100;

impl Session {
    /// Whether its files may be brought back to a checkpoint now: nothing runs (no turn, no sub-agent, no background task,
    /// no compaction), nothing waits to leave, its folder is not being made or moved.
    pub fn restorable(&self) -> bool {
        let busy = self.busy();
        let inner = self.get();
        !busy
            && !inner.preparing
            && inner.stop_request.is_none()
            && inner.auto_compaction.is_none()
            && inner.info.queued.as_ref().is_none_or(Vec::is_empty)
            && inner.info.subagents.is_empty()
            && inner.info.background.as_ref().is_none_or(Vec::is_empty)
            && inner.requests.is_empty()
    }

    /// A checkpoint of its files was kept (or its files were brought back to one): in the thread, and the oldest still kept.
    pub fn record_checkpoint(&self, ev: OfficeEvent, oldest: u64) {
        self.record(ev);
        self.set().info.checkpoint_from = (oldest > 0).then_some(Num(oldest as f64));
        self.publish();
    }

    pub fn place(&self) -> ConversationPlace {
        let inner = self.get();
        let info = &inner.info;
        let on_agents = info.provider.is_some() || info.provider_conversations.is_some() || info.pending_handoff.is_some();
        let agents = on_agents.then(|| AgentsPlace { conversations: info.provider_conversations.clone(), seen: info.provider_seen.clone(), handoff: info.pending_handoff.clone() });
        ConversationPlace { conversation_id: info.conversation_id.clone(), fork_of: info.fork_of.clone(), fork_at: info.fork_at.clone(), resumable: info.resumable, agents }
    }

    /// Goes on from another place in its conversations. `files_follow`: its files are as they were there.
    fn go_to_place(&self, place: ConversationPlace, files_follow: bool) {
        let left = self.get().info.resumable.then(|| self.conversation_id());
        let mut inner = self.set();
        if let Some(left) = left {
            let kept = inner.info.left_conversations.get_or_insert_default();
            if !kept.contains(&left) {
                kept.push(left);
                kept.drain(..kept.len().saturating_sub(MAX_LEFT));
            }
        }
        let info = &mut inner.info;
        (info.conversation_id, info.fork_of, info.fork_at, info.resumable) = (place.conversation_id, place.fork_of, place.fork_at, place.resumable);
        let agents = place.agents.unwrap_or_default();
        (info.provider_conversations, info.provider_seen, info.pending_handoff) = (agents.conversations, agents.seen, agents.handoff);
        info.provider_fork = None;
        info.files_moved_on = !files_follow;
        info.context = None;
        info.cache = None;
        info.result = None;
        (info.told_shared_browser, info.told_chrome, info.told_secrets, info.told_workers) = (false, false, false, false);
        info.told_mods = false;
        inner.shell_notes.clear();
        inner.suggestion = None;
    }

    /// The model chosen for what it runs on: Claude's, or its agent's own.
    fn chosen_model(&self) -> String {
        let inner = self.get();
        match &inner.info.provider {
            None => inner.info.model.clone(),
            Some(provider) => inner.info.provider_models.as_ref().and_then(|models| models.get(provider)).cloned().unwrap_or_default(),
        }
    }

    fn choose_model(&self, model: String) {
        let mut inner = self.set();
        let Some(provider) = inner.info.provider.clone() else {
            inner.info.model = model;
            return;
        };
        let models = inner.info.provider_models.get_or_insert_default();
        if model.is_empty() {
            models.remove(&provider);
        } else {
            models.insert(provider, model);
        }
    }

    /// Takes the events from `from` to `to` (None: the last one) out of the thread; returns the number of the cut.
    fn hide(&self, why: CutReason, from: f64, to: Option<f64>, exchanges: Option<usize>, files: Option<u64>) -> f64 {
        let to = Num(to.unwrap_or_else(|| self.deps.log().last_seq()));
        self.record(OfficeEvent::Cut { why, from: Num(from), to, exchanges: exchanges.map(|count| Num(count as f64)), files: files.map(|count| Num(count as f64)) });
        self.deps.log().last_seq()
    }

    /// Back before the message `before`. `restored`: the checkpoint of the files as they were, and how many were brought
    /// back.
    pub fn go_back(&self, before: f64, place: ConversationPlace, exchanges: usize, restored: Option<(u64, u64)>) {
        let was = self.place();
        let cut = self.hide(CutReason::Rewind, before, None, Some(exchanges), restored.map(|(_, files)| files));
        self.go_to_place(place, restored.is_some());
        {
            let mut inner = self.set();
            inner.info.rewound = Some(Rewound { cut: Num(cut), place: was, checkpoint: restored.map(|(before, _)| Num(before as f64)) });
            inner.info.versions = None;
        }
        self.publish();
    }

    pub fn undo_back(&self) {
        let Some(rewound) = self.get().info.rewound.clone() else { return };
        self.record(OfficeEvent::Uncut { of: rewound.cut });
        self.go_to_place(rewound.place, true);
        self.set().info.rewound = None;
        self.publish();
    }

    /// The message `ask` sent again from `place`, on `model`: what it got before is one version, the next answer another.
    /// Refused (too many sessions alive): everything stays as it was.
    pub fn ask_again(&self, ask: &LoggedEvent, place: ConversationPlace, images: Vec<ImageUpload>, restored: Option<u64>, model: &str) -> Result<(), String> {
        let OfficeEvent::Start { text, files, sender, .. } = &ask.ev else { return Err(st().rewind.gone.to_owned()) };
        let current_model = self.chosen_model();
        let versions = self.get().info.versions.clone().unwrap_or_else(|| AnswerVersions {
            list: vec![AnswerVersion { from: ask.seq, to: Num(0.0), model: current_model, place: self.place(), cut: None, checkpoint: None }],
            shown: Num(0.0),
        });
        let shown = versions.shown.0 as usize;
        let mut left = versions.list[shown].clone();
        if left.to.0 == 0.0 {
            left.to = Num(self.deps.log().last_seq());
        }
        left.place = self.place();
        left.checkpoint = restored.map(|number| Num(number as f64)).or(left.checkpoint);
        let cut = self.hide(CutReason::Retry, left.from.0, Some(left.to.0), None, None);
        left.cut = Some(Num(cut));
        let next = AnswerVersion { from: Num(cut + 1.0), to: Num(0.0), model: model.to_owned(), place: place.clone(), cut: None, checkpoint: None };
        self.go_to_place(place, restored.is_some());
        self.choose_model(model.to_owned());
        let files = files.iter().flatten().map(|file| file.id.clone()).collect();
        let author = sender.clone().map_or(Author::User, Author::Session);
        if let Err(error) = self.deliver(text, images, files, None, None, author) {
            self.record(OfficeEvent::Uncut { of: Num(cut) });
            self.go_to_place(left.place, false);
            self.choose_model(left.model);
            self.publish();
            return Err(error);
        }
        let mut list = versions.list;
        list[shown] = left;
        list.push(next);
        self.set().info.versions = Some(AnswerVersions { shown: Num((list.len() - 1) as f64), list });
        self.publish();
        Ok(())
    }

    /// Shows the answer number `at` in place of the one shown.
    pub fn show_version(&self, at: usize, restored: Option<u64>) {
        let Some(versions) = self.get().info.versions.clone() else { return };
        let shown = versions.shown.0 as usize;
        let (Some(target), Some(current)) = (versions.list.get(at), versions.list.get(shown)) else { return };
        let mut left = current.clone();
        if left.to.0 == 0.0 {
            left.to = Num(self.deps.log().last_seq());
        }
        left.model = self.chosen_model();
        left.place = self.place();
        left.checkpoint = restored.map(|number| Num(number as f64)).or(left.checkpoint);
        left.cut = Some(Num(self.hide(CutReason::Version, left.from.0, Some(left.to.0), None, None)));
        if let Some(of) = target.cut {
            self.record(OfficeEvent::Uncut { of });
        }
        self.go_to_place(target.place.clone(), restored.is_some());
        let mut list = versions.list.clone();
        list[at].cut = None;
        list[shown] = left;
        self.choose_model(target.model.clone());
        self.set().info.versions = Some(AnswerVersions { shown: Num(at as f64), list });
        self.publish();
    }

    pub fn forked_from(&self, from: &str, name: &str) {
        self.record(OfficeEvent::Forked { from: from.to_owned(), name: name.to_owned() });
    }

    pub fn mark_unread(&self) {
        if self.get().info.unread {
            return;
        }
        self.set().info.unread = true;
        self.publish();
    }

    /// Its account is signed in again: Claude is told to go on on a new process, with the queue after it, unless it left
    /// the room meanwhile.
    pub fn signed_in_again(&self) {
        if !self.get().info.signed_out {
            return;
        }
        self.set().info.signed_out = false;
        let waits = {
            let inner = self.get();
            inner.info.provider.is_none() && inner.info.resting != Some(true) && !inner.preparing && inner.stop_request.is_none() && switchable(&inner.context)
        };
        if !waits || self.busy() || self.paused() {
            self.publish();
            return;
        }
        {
            let mut inner = self.set();
            let queued = inner.info.queued.get_or_insert_default();
            if !queued.first().is_some_and(|message| message.text.starts_with("/clear")) {
                queued.insert(0, QueuedMessage::new(random_id(), st().limit.signed_in.to_owned()));
            }
        }
        let after = Box::new(|session: std::rc::Rc<Session>| session.send_queued_or_say()) as crate::sessions::session::After;
        if !self.release(st().sessions.stopped.signed_in, Some(after)) {
            self.send_queued_or_say();
        }
    }
}
