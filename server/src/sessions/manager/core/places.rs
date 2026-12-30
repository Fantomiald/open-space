//! The places of the live processes, and the sessions that rest once done.

use std::rc::Rc;
use std::time::Duration;

use shared::accounts::app::shared_places;
use shared::types::Num;
use tokio::task::spawn_local;
use tokio::time::sleep;

use crate::automation::watch::spawned::may_rest_when_done;
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::{After, Session, StopReason};

/// How long a session an automaton or a pipeline launched waits after a turn done before resting (the bots look every
/// 2 s).
const REST_WHEN_DONE: Duration = Duration::from_secs(5);

/// Its process is alive but asked to go, having waited long enough: it no longer counts against the limit.
fn leaving(session: &Session) -> bool {
    session.alive() && session.get().stop_request.as_ref().is_some_and(|request| request.reason == StopReason::Idle)
}

impl SessionManager {
    pub fn live_count(&self) -> usize {
        self.all().iter().filter(|session| session.alive() && !leaving(session)).count()
    }

    /// Room for one more process, at the limit: the session waiting the longest for a message lets its process go (it
    /// resumes its conversation on the next one). One at work, asking something or keeping its process is left alone.
    pub(crate) fn make_room(&self, starting: &str) -> bool {
        let mut waiting: Vec<(Num, Rc<Session>)> = self
            .all()
            .into_iter()
            .filter(|session| session.alive() && !leaving(session) && session.id() != starting)
            .map(|session| {
                let since = session.get().info.state_since;
                (since, session)
            })
            .collect();
        waiting.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
        waiting.iter().any(|(_, session)| session.release(st().sessions.stopped.for_room, None))
    }

    /// Snowkite stops: nothing more leaves its queue, what is sent now is kept there for the next start.
    pub fn hold_queue(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.hold();
        }
    }

    /// A message sent to it now would start a process: it has none, and nothing else holds its queue.
    pub fn sleeps(&self, id: &str) -> bool {
        self.get(id).is_some_and(|session| !session.alive() && !session.is_preparing() && !session.paused())
    }

    /// How many more processes may start now: when fewer than `wanted`, the sessions waiting the longest for a message let
    /// theirs go first, as for one.
    pub fn room_for(&self, wanted: i64) -> i64 {
        self.room_under(self.deps.config().max_live as i64, wanted)
    }

    /// `room_for` for the runs and pipeline agents, which stop short of the places kept for the user. When the user's own
    /// sessions hold so many that letting idle ones go would still leave no place, none is let go.
    pub fn shared_room_for(&self, wanted: i64) -> i64 {
        let max = i64::from(shared_places(u32::try_from(self.deps.config().max_live).unwrap_or(u32::MAX)));
        let excess = self.live_count() as i64 + wanted - max;
        let idle = self.all().iter().filter(|session| !leaving(session) && session.releasable()).count() as i64;
        // with fewer idle than the excess, a place may still come out of it when several were asked for
        if excess - idle >= wanted { max - self.live_count() as i64 } else { self.room_under(max, wanted) }
    }

    fn room_under(&self, max: i64, wanted: i64) -> i64 {
        let mut freed = true;
        while freed && max - (self.live_count() as i64) < wanted {
            freed = self.make_room("");
        }
        max - self.live_count() as i64
    }

    /// A session an automaton or a pipeline started rests a moment after a turn done, so that it frees its place; a turn
    /// since, or anything left for the user, keeps it. A message wakes it up.
    pub(crate) fn rest_when_done(&self, id: &str) {
        let Some(info) = self.get(id).map(|session| session.snapshot()).filter(|info| info.rest_when_done) else { return };
        let (manager, id, turns) = (self.this.clone(), id.to_owned(), info.turns);
        spawn_local(async move {
            sleep(REST_WHEN_DONE).await;
            let Some(manager) = manager.upgrade() else { return };
            let Some(session) = manager.get(&id) else { return };
            let info = session.snapshot();
            if manager.stopping() || info.turns != turns || !may_rest_when_done(&info) {
                return;
            }
            // closed, a pipeline's agent would no longer hear of the pull request it watches: only its process goes
            let watches = info.team.is_some() && info.pull_requests.iter().flatten().any(|link| link.watched);
            let rest: After = Box::new(|session| drop(spawn_local(session.rest())));
            if !(watches && session.release(st().sessions.stopped.idle, Some(rest))) {
                session.rest().await;
            }
            manager.deps.on_rested_alone(&id);
        });
    }
}
