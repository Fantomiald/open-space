use serde_json::Value;
use shared::types::{ImageUpload, OfficeEvent, SessionState};

use crate::base::json::Json;
use crate::base::secrets::random_id;
use crate::i18n::st;
use crate::sessions::session::{Author, LastAsk, Session};

fn lifecycle(message: &Json) -> Option<(&str, &str)> {
    let field = |name: &str| message.get(name).and_then(Value::as_str);
    (field("type") == Some("command_lifecycle")).then(|| field("command_uuid").zip(field("state"))).flatten()
}

impl Session {
    fn takes_steering(&self, message: &str) -> bool {
        let inner = self.get();
        inner.info.steers
            && inner.info.provider.is_none()
            && matches!(inner.context, SessionState::Work | SessionState::Perm)
            && inner.info.compacting.is_none()
            && inner.info.pending_switch.is_none()
            && inner.info.paused_until.is_none()
            && inner.stop_request.is_none()
            && inner.auto_compaction.is_none()
            && inner.release_after_turn.is_none()
            && !inner.interrupted
            && !inner.preparing
            && !message.starts_with('/')
    }

    pub fn steer(&self, message: &str, images: Vec<ImageUpload>, files: Vec<String>) -> Result<(), String> {
        let clean = crate::base::text::trim(message).to_owned();
        let process = self.live().filter(|_| self.takes_steering(&clean));
        let Some(process) = process else { return self.send_typed(message, images, files) };
        if let Some(refused) = self.deps.over_budget() {
            return Err(refused);
        }
        let id = random_id();
        if !self.queue_steered(&id, &clean, &images, &files) {
            return Ok(());
        }
        let attached: Vec<_> = self.uploaded(&files).into_iter().map(|(_, path)| path).collect();
        let attached = if attached.is_empty() { String::new() } else { (st().prompt.attached)(&attached) };
        let whole = [clean.clone(), self.deps.mentioned(&clean), attached].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
        process.steer(&id, &whole, &images);
        self.publish();
        Ok(())
    }

    pub(crate) fn has_steered(&self) -> bool {
        self.get().info.queued.iter().flatten().any(|message| message.steering)
    }

    pub(crate) fn recall_steered(&self) {
        let recalled: Vec<String> = {
            let mut inner = self.set();
            let steered = inner.info.queued.iter_mut().flatten().filter(|message| message.steering);
            steered
                .map(|message| {
                    message.steering = false;
                    message.id.clone()
                })
                .collect()
        };
        let Some(process) = self.live() else { return };
        for id in recalled {
            process.unsteer(&id);
        }
    }

    pub(crate) fn hear_lifecycle(&self, message: &Json) -> bool {
        let Some((id, state)) = lifecycle(message) else { return message.get("type").is_some_and(|kind| kind == "command_lifecycle") };
        if !std::mem::replace(&mut self.set().info.steers, true) {
            self.publish();
        }
        match state {
            "started" => self.read_steered(id),
            "cancelled" => self.withdrawn(id),
            _ => {}
        }
        true
    }

    fn read_steered(&self, id: &str) {
        let Some(message) = self.get().info.queued.iter().flatten().find(|message| message.id == id).cloned() else { return };
        let (images, files) = self.drop_queued(id);
        self.set().withdrawing.retain(|each| each != id);
        let starts = !self.get().turn_output;
        if starts {
            let mut inner = self.set();
            inner.interrupted = false;
            inner.last_ask = Some(LastAsk { text: message.text.clone(), images, files: files.clone(), handoff: None, relay: None, author: Author::User });
        }
        let files: Vec<_> = self.uploaded(&files).into_iter().map(|(file, _)| file).collect();
        self.record(OfficeEvent::Start {
            text: message.text,
            images: (!message.kept_images.is_empty()).then_some(message.kept_images),
            files: (!files.is_empty()).then_some(files),
            handoff: false,
            quiet: false,
            sender: None,
            steered: !starts,
        });
        self.publish();
    }

    pub(crate) fn withdraw(&self, id: &str) {
        self.set().withdrawing.push(id.to_owned());
        if let Some(process) = self.live() {
            process.unsteer(id);
        }
    }

    fn withdrawn(&self, id: &str) {
        let asked = {
            let mut inner = self.set();
            let before = inner.withdrawing.len();
            inner.withdrawing.retain(|each| each != id);
            inner.withdrawing.len() != before
        };
        if asked {
            self.drop_queued(id);
            self.publish();
        }
    }
}
