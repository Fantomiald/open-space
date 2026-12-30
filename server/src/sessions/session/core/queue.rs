//! What is sent to a session: it leaves now, or waits in the queue.

use shared::types::{Handoff, ImageUpload, Num, QueuedMessage, SessionSender};

use crate::agents::specs::labels::agent_label;
use crate::agents::specs::limit_question::random_id;
use crate::base::text;
use crate::i18n::st;
use crate::sessions::session::{Author, Inner, MAX_FIRST_MESSAGE, Session};
use crate::sessions::store::state::MachineInput;

fn count(number: usize) -> Option<Num> {
    (number > 0).then_some(Num(number as f64))
}

impl Session {
    /// A message from the user. During a turn it waits in the queue (the user sees it, can take it back, or interrupt the
    /// turn to send it at once with send_now); it leaves when the turn ends. Otherwise it leaves now, after anything still
    /// queued. `quiet`: an external agent's report, which the thread shows otherwise.
    pub fn send(&self, message: &str, images: Vec<ImageUpload>, files: Vec<String>, quiet: bool) -> Result<(), String> {
        if self.queue(message, images, files, if quiet { Author::ExternalAgent } else { Author::User })? { self.send_queued() } else { Ok(()) }
    }

    pub fn send_from(&self, sender: SessionSender, message: &str) -> Result<(), String> {
        if self.queue(message, Vec::new(), Vec::new(), Author::Session(sender))? { self.send_queued() } else { Ok(()) }
    }

    /// [`send`](Self::send) for a message the user typed. When no process can start for it (too many alive) it waits in
    /// the queue, shown, and the thread says why: told as failed, it would be put back in their box and could go twice.
    pub fn send_typed(&self, message: &str, images: Vec<ImageUpload>, files: Vec<String>) -> Result<(), String> {
        self.let_queue_go();
        if self.queue(message, images, files, Author::User)? {
            self.send_queued_or_say();
        }
        Ok(())
    }

    /// A turn that failed, or that the user stopped, leaves the queue where it is: sent into an outage it would be lost, and
    /// after a stop it is not what the user wants now. What is sent for them meanwhile leaves alone.
    pub(crate) fn hold_queue(&self) {
        for message in self.set().info.queued.iter_mut().flatten() {
            message.held = true;
        }
    }

    pub fn let_queue_go(&self) {
        for message in self.set().info.queued.iter_mut().flatten() {
            message.held = false;
        }
    }

    pub(crate) fn has_leaving(&self) -> bool {
        self.get().info.queued.iter().flatten().any(|message| !message.held && !message.steering)
    }

    /// Puts a message in the queue; true when the queue is to leave now.
    fn queue(&self, message: &str, images: Vec<ImageUpload>, files: Vec<String>, author: Author) -> Result<bool, String> {
        let clean = text::trim(message).to_owned();
        if clean.is_empty() && images.is_empty() && files.is_empty() {
            return Ok(false);
        }
        if self.get().stop_request.is_some() {
            return Err(st().sessions.closing.to_owned());
        }
        for id in &files {
            self.deps.renew_upload(id);
        }
        {
            let mut inner = self.set();
            if !author.quiet() && inner.info.first_message.is_none() && !clean.is_empty() && !clean.starts_with('/') {
                inner.info.first_message = Some(text::slice(&clean, 0, Some(MAX_FIRST_MESSAGE as i64)));
            }
            let queued = QueuedMessage { quiet: author.quiet(), sender: author.sender().cloned(), ..QueuedMessage::new(random_id(), clean) };
            self.put(&mut inner, queued, images, files);
        }
        if self.busy() || self.get().preparing || self.paused() {
            self.publish();
            return Ok(false);
        }
        if let Some(pending) = self.live_switch() {
            if !self.can_hand_over() {
                self.publish();
                return Ok(false);
            }
            let stopping = self.alive();
            self.hand_over(pending.to, pending.reason, stopping);
            if stopping {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn put(&self, inner: &mut Inner, message: QueuedMessage, images: Vec<ImageUpload>, files: Vec<String>) {
        let message = QueuedMessage { images: count(images.len()), files: count(files.len()), kept_images: self.keep_images(&images), kept_files: files.clone(), ..message };
        if !images.is_empty() {
            inner.queued_images.insert(message.id.clone(), images);
        }
        if !files.is_empty() {
            inner.queued_files.insert(message.id.clone(), files);
        }
        inner.info.queued.get_or_insert_default().push(message);
    }

    pub(crate) fn queue_steered(&self, id: &str, clean: &str, images: &[ImageUpload], files: &[String]) -> bool {
        if clean.is_empty() && images.is_empty() && files.is_empty() {
            return false;
        }
        for file in files {
            self.deps.renew_upload(file);
        }
        let message = QueuedMessage { steering: true, ..QueuedMessage::new(id.to_owned(), clean.to_owned()) };
        self.put(&mut self.set(), message, images.to_vec(), files.to_vec());
        true
    }

    pub(crate) fn drop_queued(&self, queue_id: &str) -> (Vec<ImageUpload>, Vec<String>) {
        let mut inner = self.set();
        let kept = (inner.queued_images.remove(queue_id).unwrap_or_default(), inner.queued_files.remove(queue_id).unwrap_or_default());
        inner.info.queued =
            inner.info.queued.take().map(|queued| queued.into_iter().filter(|message| message.id != queue_id).collect::<Vec<_>>()).filter(|queued| !queued.is_empty());
        kept
    }

    /// Takes a message back from the queue.
    pub fn unqueue(&self, queue_id: &str) {
        let steering = self.get().info.queued.iter().flatten().any(|message| message.id == queue_id && message.steering);
        if steering && self.alive() {
            return self.withdraw(queue_id);
        }
        self.drop_queued(queue_id);
        self.publish();
    }

    pub fn cut_in(&self, message: &str, images: Vec<ImageUpload>, files: Vec<String>) -> Result<(), String> {
        let working = self.busy();
        self.send_typed(message, images, files)?;
        if working && self.busy() { self.send_now() } else { Ok(()) }
    }

    /// Sends the queue now: the running turn is interrupted, and the queue leaves when it ends.
    pub fn send_now(&self) -> Result<(), String> {
        self.let_queue_go();
        // its folder is being made or moved: the queue leaves once it is done
        if self.get().preparing {
            return Ok(());
        }
        if self.paused() {
            self.resume_after_limit();
            return Ok(());
        }
        if !self.busy() {
            return self.send_queued();
        }
        self.interrupt();
        self.set().sends_after_stop = true;
        // an interrupt with no turn to stop (the session looked busy, Claude Code was waiting) never ends one: the queue
        // then leaves anyway, Claude Code takes it as soon as it can
        self.after(self.deps.grace_ms(), |session| {
            if session.busy() && session.get().info.queued.is_some() {
                session.send_queued_or_say();
            }
        });
        Ok(())
    }

    /// Sends the oldest queued messages as one: the plain ones together, a slash command alone (it must come first).
    pub(crate) fn send_queued(&self) -> Result<(), String> {
        let (held, queued): (Vec<_>, Vec<_>) = self.get().info.queued.clone().unwrap_or_default().into_iter().partition(|message| message.held || message.steering);
        // asked to go, a process may still end its turn: what is queued waits for the next one, not written into this one
        if queued.is_empty() || self.paused() || self.get().stop_request.is_some() {
            return Ok(());
        }
        if self.leave_former_account() {
            return Ok(());
        }
        let alone = queued.iter().position(|message| message.text.starts_with('/') || message.handoff.is_some() || message.quiet || message.sender.is_some());
        let size = match alone {
            Some(0) => 1,
            Some(at) => at,
            None => queued.len(),
        };
        let (batch, rest) = queued.split_at(size);
        let handoff = batch[0].handoff.clone();
        let relay = handoff.as_ref().map(|to| {
            let seen = self.get().info.provider_seen.as_ref().and_then(|seen| seen.get(to).copied());
            batch[0].relay.clone().unwrap_or(Handoff { from: "claude".to_owned(), since: seen })
        });
        let message = batch.iter().map(|message| message.text.as_str()).filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n\n");
        let images = batch.iter().flat_map(|message| self.get().queued_images.get(&message.id).cloned().unwrap_or_default()).collect();
        let files = batch.iter().flat_map(|message| self.get().queued_files.get(&message.id).cloned().unwrap_or_default()).collect();
        let shown = handoff.map(|to| (st().handoff.shown)(&agent_label(&to)));
        // the queue only shrinks once the message has left: a refusal (too many live sessions) keeps it
        self.deliver(&message, images, files, shown, relay, Author::of(&batch[0]))?;
        {
            let mut inner = self.set();
            for message in batch {
                inner.queued_images.remove(&message.id);
                inner.queued_files.remove(&message.id);
            }
            let rest = [&held, rest].concat();
            inner.info.queued = (!rest.is_empty()).then_some(rest);
        }
        self.publish();
        Ok(())
    }

    /// The queue leaves now; when no process can start (too many alive), it stays and the thread says why.
    pub(crate) fn send_queued_or_say(&self) {
        if let Err(error) = self.send_queued() {
            self.note(error);
            self.publish();
        }
    }

    pub(crate) fn keep_images(&self, images: &[ImageUpload]) -> Vec<String> {
        images.iter().filter_map(|image| self.deps.save_image(image).ok()).collect()
    }

    pub fn restore_attachments(&self) {
        let queued = self.get().info.queued.clone().unwrap_or_default();
        let number = |count: Option<Num>| count.map_or(0.0, |num| num.0);
        let mut lost = 0.0;
        let mut left = Vec::new();
        for mut message in queued {
            let asked = number(message.images) + number(message.files);
            let images: Vec<ImageUpload> = message.kept_images.iter().filter_map(|name| self.deps.kept_image(name)).collect();
            let files: Vec<String> = message.kept_files.iter().filter(|id| self.deps.upload_path(id).is_some()).cloned().collect();
            lost += (asked - (images.len() + files.len()) as f64).max(0.0);
            if message.text.is_empty() && images.is_empty() && files.is_empty() {
                continue;
            }
            (message.images, message.files) = (count(images.len()), count(files.len()));
            let mut inner = self.set();
            if !images.is_empty() {
                inner.queued_images.insert(message.id.clone(), images);
            }
            if !files.is_empty() {
                inner.queued_files.insert(message.id.clone(), files);
            }
            left.push(message);
        }
        self.set().info.queued = (!left.is_empty()).then_some(left);
        if lost > 0.0 {
            self.note((st().sessions.queued_attachments_lost)(lost));
            self.publish();
        }
    }

    /// Its folder is being made (a worktree of its own): it shows as starting, with `note` in the thread, and what is sent
    /// meanwhile waits in the queue.
    pub fn start_preparing(&self, note: &str) {
        self.set().preparing = true;
        self.note(note);
        self.apply(MachineInput::Prepare, None);
    }

    /// Its folder is being moved under it: like preparing, what is sent waits in the queue and no process starts, but
    /// nothing shows. finish_preparing ends it.
    pub fn hold(&self) {
        self.set().preparing = true;
    }

    /// The folder is ready: the queue leaves (`send`), or stays for the user to send or take back (it could not be made).
    pub fn finish_preparing(&self, send: bool) {
        self.set().preparing = false;
        self.apply(MachineInput::Prepared, None);
        if self.retry_switch(send) || !send || self.get().context != shared::types::SessionState::Wait {
            return;
        }
        // refused (too many sessions alive): the queue stays, and the thread says why
        self.send_queued_or_say();
    }

    pub fn is_preparing(&self) -> bool {
        self.get().preparing
    }

    /// Something Snowkite asks of the session itself (merge its branch, open a pull request): `prompt` goes to Claude,
    /// the thread shows `shown`, a short line in the user's name. Only between turns.
    pub fn instruct(&self, prompt: &str, shown: &str) -> Result<(), String> {
        let name = self.get().info.name.clone();
        if self.paused() {
            return Err((st().limit.paused)(&name));
        }
        if self.busy() || self.get().preparing || self.get().stop_request.is_some() || self.get().info.queued.is_some() {
            return Err((st().worktree.wait_turn)(&name));
        }
        self.deliver(prompt, Vec::new(), Vec::new(), Some(shown.to_owned()), None, Author::User)?;
        self.publish();
        Ok(())
    }
}
