//! The pictures: a look at the app's window, when the rules let it be seen, and the stream of the pages that watch.

use std::cell::{Cell, RefCell};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_util::Stream;
use shared::types::ComputerApp;
use tokio::sync::mpsc;
use tokio::task::spawn_local;

use crate::browser::session::PICTURE_HEAD;

use super::super::driver::{DriverElement, DriverReason, Look, Looker, Target};
use super::super::rules::gate::{ComputerAction, Reading, Refusal, ScreenWindow, Verdict, has_secure_field};
use super::action::{Failure, target_of, window_of, window_under};
use super::computers::{Session, SessionRef, Signal, View, aborted};
use super::*;

/// a page that does not read its pictures fast enough skips some rather than piling them up
const MAX_PENDING_BYTES: usize = 2_000_000;

/// The pictures of a session as a stream (multipart/x-mixed-replace with the browser's boundary, which an `<img>`
/// plays). It ends when the session is turned off or the device is revoked; dropping it stops watching.
pub struct Viewer {
    number: u64,
    chunks: mpsc::UnboundedReceiver<Bytes>,
    waiting: Rc<Cell<usize>>,
    /// revoked: not even what waits is given
    cut: Rc<Cell<bool>>,
    session: Weak<RefCell<Session>>,
}

/// A page watching, as its session holds it.
pub(super) struct Watching {
    number: u64,
    /// the linked device it is on; None for this computer's
    device: Option<String>,
    chunks: mpsc::UnboundedSender<Bytes>,
    waiting: Rc<Cell<usize>>,
    cut: Rc<Cell<bool>>,
}

impl Stream for Viewer {
    type Item = Bytes;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Bytes>> {
        if self.cut.get() {
            return Poll::Ready(None);
        }
        let next = self.chunks.poll_recv(context);
        if let Poll::Ready(Some(chunk)) = &next {
            self.waiting.set(self.waiting.get() - chunk.len());
        }
        next
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        if let Some(session) = self.session.upgrade() {
            session.borrow_mut().viewers.retain(|watching| watching.number != self.number);
        }
    }
}

/// The browser's part, of another type.
fn head(kind: &str) -> String {
    PICTURE_HEAD.replace("image/jpeg", kind)
}

impl Watching {
    fn write(&self, chunk: Bytes) {
        self.waiting.set(self.waiting.get() + chunk.len());
        let _ = self.chunks.send(chunk);
    }

    fn picture(&self, picture: &Picture) {
        if self.waiting.get() <= MAX_PENDING_BYTES {
            self.write([&picture.data[..], b"\r\n", head(&picture.kind).as_bytes()].concat().into());
        }
    }
}

/// elements the agent may name, at most
const MAX_CONTROLS: usize = 150;

fn controls_of(elements: &[DriverElement]) -> Vec<DriverElement> {
    let used = |each: &&DriverElement| {
        let role = &each.screen.role;
        each.at.is_some() && (each.actionable || role.ends_with("TextField") || role.ends_with("TextArea") || role.ends_with("ComboBox"))
    };
    elements.iter().filter(used).take(MAX_CONTROLS).cloned().collect()
}

/// The window a look is at: one on screen, or else the one the driver knows.
enum Seen {
    OnScreen(ScreenWindow),
    Off(Target),
}

impl Seen {
    fn id(&self) -> i64 {
        match self {
            Self::OnScreen(window) => window.id,
            Self::Off(target) => target.window_id,
        }
    }

    fn target(&self) -> Target {
        match self {
            Self::OnScreen(window) => target_of(window),
            Self::Off(target) => *target,
        }
    }
}

/// A picture as it was taken, between two readings of the screen.
struct Shot {
    target: Target,
    /// another window took its place while it was taken
    moved: bool,
    look: Look,
}

impl Computers {
    /// None for a session that has it off.
    pub fn watch(&self, session_id: &str, device_id: Option<String>) -> Option<Viewer> {
        let session = self.session(session_id).filter(|session| session.borrow().on)?;
        let number = {
            let mut state = self.state.borrow_mut();
            state.viewers += 1;
            state.viewers
        };
        let (sender, chunks) = mpsc::unbounded_channel();
        let watching = Watching { number, device: device_id, chunks: sender, waiting: Rc::default(), cut: Rc::default() };
        let viewer = Viewer { number, chunks, waiting: watching.waiting.clone(), cut: watching.cut.clone(), session: Rc::downgrade(&session) };
        let mut session = session.borrow_mut();
        let picture = session.picture.clone();
        watching.write(head(picture.as_ref().map_or("image/png", |picture| &picture.kind)).into_bytes().into());
        if let Some(picture) = picture {
            watching.picture(&picture);
        }
        session.viewers.push(watching);
        Some(viewer)
    }

    /// Devices just unlinked: their picture streams are cut at once, whatever they have read.
    pub fn cut_off(&self, device_ids: &[String]) {
        for id in self.ids() {
            let Some(session) = self.session(&id) else { continue };
            session.borrow_mut().viewers.retain(|watching| {
                let revoked = watching.device.as_ref().is_some_and(|device| device_ids.contains(device));
                watching.cut.set(revoked);
                !revoked
            });
        }
    }

    /// A picture of this window, or of the one under it when it is none for the driver; else it is tried once more.
    async fn look_at(&self, session: (&str, &Signal), window: &Seen, reading: &Reading, looker: Looker) -> Result<(Target, Look), Failure> {
        let take = async |target: Target| self.drive(Some(session), |driver| async move { driver.look(target, looker).await }).await.map(|look| (target, look));
        let Seen::OnScreen(window) = window else { return Ok(take(window.target()).await?) };
        match take(target_of(window)).await {
            Ok(taken) => Ok(taken),
            Err(error) if error.reason == DriverReason::Refused => Ok(take(target_of(window_under(reading, window).unwrap_or(window))).await?),
            Err(error) => Err(error.into()),
        }
    }

    /// The app's window and the reading that shows it, when the rules let it be seen.
    async fn seen(&self, session_id: &str, session: &SessionRef, signal: &Signal, once: Option<&ComputerApp>) -> Result<Option<(Seen, Reading)>, Failure> {
        let reading = self.fresh().await?;
        let verdict = self.verdict(session_id, &reading, &ComputerAction::Look, once.cloned(), self.server.plan_mode(session_id));
        if verdict == (Verdict::Refuse { why: Refusal::Password }) {
            self.hide(session);
        }
        if verdict != Verdict::Allow {
            return Ok(None);
        }
        let (app, pid) = {
            let session = session.borrow();
            (session.app.clone(), session.pid)
        };
        let window = match (window_of(&reading, app.as_ref()), pid) {
            (Some(window), _) => Some(Seen::OnScreen(window.clone())),
            (None, Some(pid)) => self.drive(Some((session_id, signal)), |driver| async move { driver.main_window(pid).await }).await?.map(Seen::Off),
            (None, None) => None,
        };
        Ok(window.map(|window| (window, reading)))
    }

    async fn shoot(&self, session_id: &str, session: &SessionRef, signal: &Signal, once: Option<&ComputerApp>, looker: Looker) -> Result<Option<Shot>, Failure> {
        let Some((window, reading)) = self.seen(session_id, session, signal, once).await? else { return Ok(None) };
        if looker == Looker::Agent {
            self.set_aside(session, window.target()).await;
        }
        let (target, look) = self.look_at((session_id, signal), &window, &reading, looker).await?;
        // again: what came over it or got the focus while the picture was taken
        let now = self.seen(session_id, session, signal, once).await?;
        Ok(now.map(|(now, _)| Shot { target, moved: now.id() != window.id(), look }))
    }

    /// A picture of the app's window, when the rules let it be seen and it holds no password field. `once` is the agent's
    /// look right after an action; `for_viewers`, the look is for the pages only.
    pub(super) async fn look(&self, session_id: &str, session: &SessionRef, signal: &Signal, once: Option<ComputerApp>, for_viewers: bool) -> Result<Option<Rc<Picture>>, Failure> {
        let looker = if for_viewers { Looker::Viewers } else { Looker::Agent };
        let mut shot = self.shoot(session_id, session, signal, once.as_ref(), looker).await?;
        // a suggestion that came or went over the window: once more
        if shot.as_ref().is_some_and(|shot| shot.moved) {
            shot = self.shoot(session_id, session, signal, once.as_ref(), looker).await?;
        }
        let Some(Shot { target, look, .. }) = shot.filter(|shot| !shot.moved) else { return Ok(None) };
        let Some(elements) = look.elements.filter(|elements| !has_secure_field(Some(&elements.iter().map(|each| &each.screen).collect::<Vec<_>>()))) else {
            self.hide(session);
            return Ok(None);
        };
        let shows_snowkite = self.holds_snowkite(&elements);
        let picture = {
            let mut session = session.borrow_mut();
            session.shows_snowkite = shows_snowkite;
            if !for_viewers {
                session.view = Some(View { target, size: look.size, snapshot: look.snapshot, controls: controls_of(&elements), used: false });
            }
            session.hidden = None;
            let picture = Rc::new(Picture { data: look.picture.into(), kind: look.kind, size: look.size });
            session.picture = Some(picture.clone());
            for watching in &session.viewers {
                watching.picture(&picture);
            }
            picture
        };
        self.publish();
        Ok(Some(picture))
    }

    /// One look for the viewers, when the session that acts is not using it.
    pub(super) fn peek(self: &Rc<Self>) {
        let Some(id) = self.state.borrow().holder.clone() else { return };
        let Some(session) = self.session(&id) else { return };
        let mut signal = {
            let session = session.borrow();
            if session.viewers.is_empty() || session.calls > 0 || session.card.is_some() || self.state.borrow().peeking {
                return;
            }
            session.cancel.subscribe()
        };
        self.state.borrow_mut().peeking = true;
        let computers = self.clone();
        spawn_local(async move {
            let ends = signal.clone();
            tokio::select! {
                biased;
                _ = aborted(&mut signal) => {}
                looked = computers.look(&id, &session, &ends, None, true) => {
                    if let Err(Failure::Driver(error)) = looked {
                        computers.server.log("cannot look at the screen", &error.message);
                    }
                }
            }
            computers.state.borrow_mut().peeking = false;
            computers.changed();
        });
    }
}
