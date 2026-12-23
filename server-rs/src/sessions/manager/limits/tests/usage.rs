//! The usage kept by account, and the pause of a usage limit as the list times it.

use serde_json::json;
use shared::types::{Num, OwnMessage, Quota, QuotaWindow};

use super::*;

/// An hour before the reset of the simple-turn fixture.
const BEFORE: f64 = 1_792_149_600_000.0 - HOUR;

fn window(name: &str, utilization: f64, resets_at: f64) -> QuotaWindow {
    QuotaWindow { name: name.to_owned(), utilization: Num(utilization), resets_at: Some(Num(resets_at)) }
}

fn names(quota: Option<Quota>) -> Vec<String> {
    quota.map(|quota| quota.windows.into_iter().map(|window| window.name).collect()).unwrap_or_default()
}

/// adds a model's own weekly limit (Fable) from get_usage to the header's windows and keeps it through the next rate limit event
#[tokio::test(start_paused = true)]
async fn keeps_a_models_own_window_through_the_next_rate_limit_event() {
    local(async {
        let world = World::new();
        let server = world.server(BEFORE, |_| {}).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "ping" })).await;
        server.process(0).feed("simple-turn");
        // as get_usage answers: every window, the model's own among them
        let report = |name: &str| window(name, 0.1, 1_792_800_000.0);
        let full = vec![window("five_hour", 0.01, 1_792_149_600.0), report("seven_day"), report("seven_day_fable"), report("seven_day_overage_included")];
        server.manager.set_quota(Quota { five_hour: Some(Num(0.01)), resets_at: Some(Num(1_792_149_600.0)), windows: full, seen_at: None }, "");
        assert_eq!(names(server.manager.quota()), ["five_hour", "seven_day", "seven_day_fable"]);
        server.send(&id, "again");
        server.process(0).feed("simple-turn");
        let quota = server.manager.quota().expect("a usage");
        assert_eq!(quota.five_hour, Some(Num(0.02)), "rate_limit_event refreshed the five hours");
        assert_eq!(quota.seen_at, Some(Num(BEFORE)));
        assert_eq!(names(Some(quota.clone())), ["five_hour", "seven_day", "seven_day_fable"], "and the Fable row stayed");
        let told = server.deps.messages.borrow().iter().rev().find_map(|message| if let OwnMessage::Quota { quota } = &message.message { Some(quota.clone()) } else { None });
        assert_eq!(told, Some(quota), "the header is told");
        server.stop().await;
    })
    .await;
}

/// keeps the last five-hour usage across a restart, as Claude Code only reports it while a session works
#[tokio::test(start_paused = true)]
async fn keeps_the_five_hour_usage_across_a_restart() {
    local(async {
        let world = World::new();
        let first = world.server(BEFORE, |_| {}).await;
        first.create(json!({ "cwd": world.a(), "text": "ping" })).await;
        first.process(0).feed("simple-turn");
        let reported = first.manager.quota();
        assert!(reported.is_some());
        first.stop().await;
        let second = world.server(BEFORE, |_| {}).await;
        assert_eq!(second.manager.quota(), reported);
        second.stop().await;
    })
    .await;
}

/// a plan with only the week (Max Ultra) replaces the five hours of the plan before, and keeps across a restart
#[tokio::test(start_paused = true)]
async fn a_plan_with_only_the_week_replaces_the_five_hours() {
    local(async {
        let world = World::new();
        let first = world.server(BEFORE, |_| {}).await;
        let id = first.create(json!({ "cwd": world.a(), "text": "ping" })).await;
        first.process(0).feed("simple-turn");
        assert_eq!(first.manager.quota().and_then(|quota| quota.five_hour), Some(Num(0.02)));
        first.send(&id, "again");
        first.process(0).feed("simple-turn-weekly-only");
        let weekly = Quota { five_hour: None, resets_at: None, windows: vec![window("seven_day", 0.04, 1_797_840_000.0)], seen_at: Some(Num(BEFORE)) };
        assert_eq!(first.manager.quota().as_ref(), Some(&weekly), "no five hours left over from the plan before");
        first.stop().await;
        let second = world.server(BEFORE, |_| {}).await;
        assert_eq!(second.manager.quota(), Some(weekly));
        second.stop().await;
    })
    .await;
}

fn resumes(text: &str) -> bool {
    text.starts_with("La limite est repartie à zéro: reprends où tu en étais.")
}

/// pauses until the reset, keeps what is sent meanwhile, then its timer resumes with the queue after it
#[tokio::test(start_paused = true)]
async fn pauses_until_the_reset_then_resumes_with_the_queue() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - 2.0 * HOUR, |_| {}).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)));
        assert_eq!(server.find(&id).state.as_str(), "wait");
        server.send(&id, "and then this");
        assert_eq!(server.sent().len(), 1, "nothing reaches Claude during the pause");
        server.deps.clock.set(RESET + 59_000.0);
        server.pass(2.0 * HOUR + 59_000.0).await;
        assert_eq!(server.sent().len(), 1, "not before a minute past the reset");
        server.deps.clock.set(RESET + 60_000.0);
        server.pass(1_100.0).await;
        let last = server.sent().pop().expect("a message");
        assert!(resumes(&last) && last.ends_with("\n\nand then this"), "{last}");
        assert_eq!(server.find(&id).paused_until, None);
        assert_eq!(server.find(&id).queued, None);
        server.stop().await;
    })
    .await;
}

/// The computer slept past the reset: the timer's own time did not move, the clock did.
#[tokio::test(start_paused = true)]
async fn resumes_within_a_minute_of_a_clock_that_jumped_past_the_reset() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - 5.0 * HOUR, |_| {}).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.deps.clock.set(RESET + HOUR);
        server.pass(61_000.0).await;
        assert_eq!(server.find(&id).paused_until, None);
        assert!(server.sent().last().is_some_and(|text| resumes(text)));
        server.stop().await;
    })
    .await;
}

/// resumes at once after a restart when the reset is past
#[tokio::test(start_paused = true)]
async fn resumes_at_once_after_a_restart() {
    local(async {
        let world = World::new();
        let first = world.server(RESET - HOUR, |_| {}).await;
        let id = first.create(json!({ "cwd": world.a(), "text": "go" })).await;
        first.hit(0);
        first.send(&id, "queued before the restart");
        first.stop().await;
        let second = world.server(RESET + 120_000.0, |_| {}).await;
        let last = second.sent().pop().expect("a message");
        assert!(resumes(&last) && last.ends_with("queued before the restart"), "{last}");
        assert_eq!(second.find(&id).paused_until, None);
        second.stop().await;
    })
    .await;
}

/// keeps the pause across a restart while the reset is ahead
#[tokio::test(start_paused = true)]
async fn keeps_the_pause_across_a_restart() {
    local(async {
        let world = World::new();
        let first = world.server(RESET - HOUR, |_| {}).await;
        let id = first.create(json!({ "cwd": world.a(), "text": "go" })).await;
        first.hit(0);
        first.stop().await;
        let second = world.server(RESET - HOUR, |_| {}).await;
        assert_eq!(second.find(&id).paused_until, Some(Num(RESET)));
        assert_eq!(second.processes(), 0);
        second.stop().await;
    })
    .await;
}

/// Nothing goes on by itself once the server stops.
#[tokio::test(start_paused = true)]
async fn a_stopped_server_resumes_nothing() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, |_| {}).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        let (manager, deps) = (server.manager.clone(), server.deps.clone());
        server.stop().await;
        deps.clock.set(RESET + HOUR);
        wait((2.0 * HOUR) as u64).await;
        assert_eq!(deps.processes.borrow().len(), 1);
        assert!(manager.list().iter().any(|session| session.id == id && session.paused_until.is_some()));
    })
    .await;
}
