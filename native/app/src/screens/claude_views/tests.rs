//! The panels and the meter on news the test gives, from the answers of Claude Code in `server/fixtures/inspect.json`;
//! what they ask is read as it leaves.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, el, row};
use serde_json::{Value, json};
use snowkite_core::help::format::Locale;
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::protocol::InspectView;
use snowkite_core::state::desk::PanelView;

use super::ClaudeViews;
use crate::theme::sizes;
use crate::{Panel, Snowkite};

thread_local! {
    /// it only moves when a test says so
    static CLOCK: Cell<Instant> = Cell::new(Instant::now());
}

pub(super) fn clock() -> Instant {
    CLOCK.get()
}

/// As the window draws them: the panel, and the meter at the bottom of it.
fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let panel = match app.state.desk.ui().panel("a") {
        PanelView::Inspect(_) => ClaudeViews::of(app, "a", cx),
        _ => el().key("the-conversation"),
    };
    let meter = row().w_full().h(40.0).px(400.0).child(super::meter(app, "a", cx));
    col().w_full().h_full().child(col().w_full().grow(1.0).min_h(0.0).child(panel)).child(meter)
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../../server/fixtures/inspect.json")).expect("the fixture")
}

/// The servers of the fixture as the server tells them (`parseMcpServers`).
fn servers() -> Vec<Value> {
    let all = fixture()["mcp_status"]["mcpServers"].as_array().expect("servers").clone();
    let told = |server: &Value| {
        let mut one = json!({ "name": server["name"], "state": server["status"], "source": server["source"], "transport": server["config"]["type"], "tools": server["tools"].as_array().map_or(0, Vec::len) });
        if server["error"].is_string() {
            one["error"] = server["error"].clone();
        }
        one
    };
    all.iter().filter(|server| server["name"].is_string()).map(told).collect()
}

fn mcp(servers: &[Value]) -> Value {
    json!({ "view": "mcp", "servers": servers })
}

fn with_state(name: &str, state: &str) -> Value {
    let mut all = servers();
    for server in all.iter_mut().filter(|server| server["name"] == name) {
        server["state"] = json!(state);
    }
    mcp(&all)
}

fn context(used: u64) -> Value {
    let of = &fixture()["get_context_usage"];
    json!({ "view": "context", "usage": { "model": of["model"], "used": used, "max": of["maxTokens"], "categories": of["categories"], "memoryFiles": of["memoryFiles"], "autoCompactAt": of["autoCompactThreshold"] } })
}

fn usage(plan: &str) -> Value {
    let of = &fixture()["get_usage"];
    let kinds = ["session", "weekly", "weeklyModel"];
    let limits = of["rate_limits"]["limits"].as_array().expect("limits").iter().zip(kinds);
    let limits: Vec<Value> = limits
        .map(|(limit, kind)| {
            let mut one = json!({ "kind": kind, "percent": limit["percent"], "resetsAt": null });
            if let Some(model) = limit["scope"]["model"]["display_name"].as_str() {
                one["model"] = json!(model);
            }
            one
        })
        .collect();
    let (spent, week) = (&of["session"], &of["behaviors"]["week"]);
    let shares = |key: &str| -> Vec<Value> {
        let all = week[key].as_array().expect("shares").iter().filter(|one| one["pct"] != 0);
        all.map(|one| json!({ "name": one["name"], "percent": one["pct"] })).collect()
    };
    json!({ "view": "usage", "report": {
        "plan": plan, "limits": limits,
        "session": { "costUsd": spent["total_cost_usd"], "durationMs": spent["total_duration_ms"], "apiMs": spent["total_api_duration_ms"], "linesAdded": 120, "linesRemoved": 31 },
        "week": { "requests": week["request_count"], "sessions": week["session_count"], "skills": shares("skills"), "agents": shares("agents"), "mcpServers": shares("mcp_servers") },
    } })
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn session(more: Value) -> Value {
    let mut session =
        json!({ "id": "a", "name": "Ada", "title": "Pay", "state": "wait", "cwd": "/Users/me/projects/app", "turns": 1, "context": { "used": 24_373, "max": 1_000_000 } });
    for (key, value) in more.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

impl Bench {
    fn new() -> Self {
        Self::on(session(json!({})))
    }

    fn on(session: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let size = (900., 1600.);
        let mut spec = AppSpec::<Snowkite>::without_init("Views", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, waiting, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent };
        bench.hello(session);
        bench.rt.update(|app, tx| app.show("a", tx));
        bench.draw();
        bench.asked();
        bench
    }

    fn hello(&mut self, session: Value) {
        self.up.store(true, Ordering::SeqCst);
        self.says(json!({ "t": "hello", "sessions": [session], "preferences": { "language": "en" } }));
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn pass(&mut self, seconds: f64) {
        CLOCK.set(CLOCK.get() + Duration::from_secs_f64(seconds));
        self.draw();
    }

    fn says(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn told(&mut self, more: Value) {
        self.says(json!({ "t": "session", "session": session(more) }));
    }

    fn answers(&mut self, inspection: Value) {
        self.says(json!({ "t": "inspection", "sessionId": "a", "inspection": inspection }));
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    /// What typing /mcp, /context or /usage does.
    fn open(&mut self, view: InspectView) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.show_panel(PanelView::Inspect(view))));
        self.draw();
    }

    fn press(&mut self, name: &str) {
        if let Err(why) = self.rt.try_click_by_role("button", name) {
            panic!("{why}");
        }
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    /// What was asked of Claude Code since the last time.
    fn asked(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("JSON"));
        all.filter(|message| ["inspect", "mcpAction", "send"].iter().any(|kind| message["t"] == *kind)).collect()
    }

    fn reads(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(serde_json::to_string(words).expect("words").trim_matches('"'))
    }

    #[track_caller]
    fn must_read(&self, all: &[&str]) {
        for words in all {
            assert!(self.reads(words), "{words:?} is not in {}", self.rt.accessibility_json());
        }
    }

    fn has(&self, role: &str, name: &str) -> usize {
        self.rt.find_all_by_role(role, name).len()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        found.unwrap_or_else(|| panic!("{key} is not drawn")).rect
    }

    fn back_to_the_conversation(&self) -> bool {
        self.rt.state.state.desk.ui().panel("a") == PanelView::Thread
    }
}

fn asks(view: &str) -> Value {
    json!({ "t": "inspect", "sessionId": "a", "view": view })
}

fn acts(server: &str, action: &str) -> Value {
    json!({ "t": "mcpAction", "sessionId": "a", "server": server, "action": action })
}

#[test]
fn the_servers_are_in_groups_what_needs_the_user_first() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    assert_eq!(bench.asked(), [asks("mcp")]);
    bench.must_read(&["Querying Claude Code…"]);
    bench.answers(mcp(&servers()));
    bench.must_read(&[
        "7 servers · 2 connected · 3 to fix",
        "Server rejected the configured Authorization header (HTTP 401).",
        "context7 plugin · HTTP · sign-in needed",
        "Your settings · HTTP · 2 tools",
    ]);
    // without what Claude Code puts before their names
    assert_eq!(["Gmail", "context7", "claude.ai Gmail", "plugin:context7:context7"].map(|name| bench.has("label", name)), [1, 1, 0, 0]);
    let top = |name: &str| bench.rect(&format!("mcp-a-{name}"))[1];
    let order = ["github", "claude.ai Gmail", "plugin:context7:context7", "docs", "billing", "flags", "analytics"];
    assert!(order.windows(2).all(|pair| top(pair[0]) < top(pair[1])), "{:?}", order.map(top));
    assert_eq!([bench.has("button", "Reconnect"), bench.has("button", "Sign in"), bench.has("button", "Turn on"), bench.has("button", "Turn off")], [1, 2, 1, 5]);
    bench.must_read(&["~/projects/app"]);
}

#[test]
fn a_session_without_servers_says_how_to_add_one() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    bench.answers(mcp(&[]));
    bench.must_read(&["No MCP server", "claude mcp add"]);
}

#[test]
fn a_failed_server_is_connected_again_and_is_busy_until_the_answer() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    bench.answers(mcp(&servers()));
    bench.asked();
    bench.press("Reconnect");
    bench.press("Reconnect");
    assert_eq!(bench.asked(), [acts("github", "reconnect")], "a second press does nothing");
    bench.answers(with_state("github", "connected"));
    assert_eq!(bench.has("button", "Reconnect"), 0);
    bench.must_read(&["7 servers · 3 connected · 2 to fix"]);
}

#[test]
fn a_sign_in_opens_its_page_then_is_looked_at_until_it_is_done() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    let only = |state: &str| mcp(&[json!({ "name": "claude.ai Gmail", "state": state, "source": "claudeai", "transport": "claudeai-proxy", "tools": 0 })]);
    bench.answers(only("needs-auth"));
    bench.asked();
    bench.pass(10.0);
    assert_eq!(bench.asked(), Vec::<Value>::new(), "nothing is asked before the sign-in");
    bench.press("Sign in");
    assert_eq!(bench.asked(), [acts("claude.ai Gmail", "authenticate")]);
    bench.answers(only("needs-auth"));
    bench.must_read(&["Finish signing in"]);
    bench.pass(2.1);
    assert_eq!(bench.asked(), [asks("mcp")]);
    bench.answers(only("needs-auth"));
    bench.press("Check the connection");
    assert_eq!(bench.asked(), [acts("claude.ai Gmail", "reconnect")]);
    bench.answers(only("connected"));
    bench.pass(10.0);
    assert_eq!(bench.asked(), Vec::<Value>::new());
}

#[test]
fn a_server_that_never_connects_is_looked_at_for_two_minutes() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    let mut times = 0;
    for _ in 0..100 {
        bench.answers(mcp(&[json!({ "name": "docs", "state": "pending", "source": "project", "transport": "stdio", "tools": 0 })]));
        bench.asked();
        bench.pass(2.1);
        times += bench.asked().len();
    }
    assert!((50..=60).contains(&times), "{times}");
}

#[test]
fn a_window_that_may_not_act_only_shows_the_servers() {
    let mut bench = Bench::new();
    bench.says(json!({ "t": "hello", "sessions": [session(json!({}))], "preferences": { "language": "en" }, "device": { "id": "d", "name": "Phone", "scope": { "messages": ["inspect"], "preferences": [] } } }));
    bench.open(InspectView::Mcp);
    bench.answers(mcp(&servers()));
    if snowkite_core::state::store::scope::is_limited(bench.rt.state.state.store.scope()) {
        assert_eq!(bench.has("button", "Reconnect") + bench.has("button", "Turn off"), 0);
    } else {
        panic!("the window is not held to a scope");
    }
}

#[test]
fn no_answer_says_so_after_a_while_and_can_be_asked_again() {
    let mut bench = Bench::new();
    for (view, name) in [(InspectView::Mcp, "mcp"), (InspectView::Context, "context"), (InspectView::Usage, "usage")] {
        bench.open(view);
        bench.pass(59.0);
        bench.must_read(&["Querying Claude Code…"]);
        assert!(bench.rt.next_wake().is_some_and(|wake| wake <= Duration::from_secs(1)), "it wakes by itself");
        bench.pass(1.5);
        assert!(!bench.reads("Querying Claude Code…"));
        bench.must_read(&["Claude Code took too long to answer."]);
        bench.asked();
        bench.press("Refresh from Claude Code");
        assert_eq!(bench.asked(), [asks(name)]);
        bench.must_read(&["Querying Claude Code…"]);
    }
    bench.answers(usage("max"));
    bench.pass(100.0);
    assert!(!bench.reads("took too long"));
}

#[test]
fn an_action_nobody_answers_gives_its_buttons_back() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    bench.answers(mcp(&servers()));
    bench.press("Reconnect");
    bench.asked();
    bench.pass(61.0);
    bench.must_read(&["Claude Code took too long to answer.", "github"]);
    bench.press("Reconnect");
    assert!(bench.asked().contains(&acts("github", "reconnect")));
}

#[test]
fn what_was_asked_as_the_server_went_is_asked_again_once_it_is_back_and_an_action_is_not() {
    let mut bench = Bench::new();
    bench.open(InspectView::Mcp);
    bench.asked();
    bench.cut();
    assert_eq!(bench.asked(), Vec::<Value>::new());
    bench.hello(session(json!({})));
    assert_eq!(bench.asked(), [asks("mcp")]);
    bench.answers(mcp(&servers()));
    bench.press("Reconnect");
    bench.asked();
    bench.cut();
    bench.hello(session(json!({})));
    assert_eq!(bench.asked(), [asks("mcp")], "its servers are read again, nothing is done twice");
    bench.answers(mcp(&servers()));
    bench.cut();
    bench.hello(session(json!({})));
    assert_eq!(bench.asked(), Vec::<Value>::new(), "a panel that has its answer starts nothing");
}

#[test]
fn each_turn_that_ends_brings_new_numbers() {
    let mut bench = Bench::new();
    bench.open(InspectView::Usage);
    bench.answers(usage("max"));
    bench.asked();
    bench.told(json!({ "state": "work" }));
    assert_eq!(bench.asked(), Vec::<Value>::new());
    bench.told(json!({ "turns": 2 }));
    assert_eq!(bench.asked(), [asks("usage"), asks("context")], "the panel, and the meter of the message box");
}

#[test]
fn the_context_is_drawn_to_scale_with_what_fills_it() {
    let mut bench = Bench::new();
    bench.open(InspectView::Context);
    bench.answers(context(24_373));
    bench.must_read(&[
        "24.4K of 1M tokens · 2%",
        "Context window 2% full",
        "Skills",
        "10K",
        "Kept for the automatic summary",
        "Loaded when used",
        "226.1K",
        "~/.claude/CLAUDE.md",
        "~/projects/app/CLAUDE.md",
        "967K",
    ]);
    assert!(!bench.reads("Free") && !bench.reads("Autocompact"));
    assert_eq!(bench.has("button", "Compact"), 0, "nothing to advise in a calm context");
    let [left, _, width, _] = bench.rect("context-a-window");
    let first = bench.rect("context-a-part-0");
    assert!((first[0] - left).abs() < 0.5 && (first[2] - width * 0.003_383).abs() < 0.5, "{first:?}");
    let kept = bench.rect("context-a-kept");
    assert!((kept[0] + kept[2] - left - width).abs() < 0.5 && (kept[2] - width * 0.033).abs() < 0.5, "{kept:?}");
}

#[test]
fn a_context_nearly_full_can_be_compacted_or_cleared() {
    for (button, command) in [("Compact", "/compact "), ("Clear", "/clear")] {
        let mut bench = Bench::new();
        bench.open(InspectView::Context);
        bench.answers(context(970_000));
        bench.must_read(&["Context nearly full"]);
        bench.asked();
        bench.press(button);
        let asked = bench.asked();
        assert!(asked.len() == 1 && asked[0]["t"] == "send" && asked[0]["text"].as_str().is_some_and(|text| text.starts_with(command)), "{asked:?}");
        assert!(bench.back_to_the_conversation());
    }
}

#[test]
fn a_command_that_cannot_leave_keeps_the_panel() {
    let mut bench = Bench::new();
    bench.open(InspectView::Context);
    bench.answers(context(970_000));
    bench.cut();
    bench.press("Compact");
    assert!(!bench.back_to_the_conversation());
}

#[test]
fn the_usage_has_the_limits_the_session_and_the_week() {
    let mut bench = Bench::new();
    bench.open(InspectView::Usage);
    bench.answers(usage("max"));
    bench.must_read(&["Max", "33%", "48%", "Fable", "$0.42", "2h34", "1m", "11,609", "120 lines added, 31 removed", "review", "general-purpose", "playwright"]);
    assert!(!bench.reads("Explore"));
    bench.press("Conversation");
    assert!(bench.back_to_the_conversation());
}

#[test]
fn without_a_plan_the_cost_is_the_one_paid() {
    let mut bench = Bench::new();
    bench.open(InspectView::Usage);
    bench.answers(usage(""));
    assert!(bench.reads(snowkite_core::words::t().session.usage.no_plan) && !bench.reads(snowkite_core::words::t().session.usage.cost_note));
}

/// The language is one for all the tests of a run: French is asked for by hand.
#[test]
fn figures_and_the_silence_are_said_in_both_languages() {
    use super::{context::percent_of, too_long, usage::money};
    assert_eq!([money(Locale::En, 0.4213), money(Locale::En, 1736.2), money(Locale::Fr, 1_234_567.891)], ["$0.42", "$1,736.20", "1\u{202f}234\u{202f}567,89\u{a0}$US"]);
    assert_eq!([percent_of(Locale::En, 24_373, 1_000_000), percent_of(Locale::Fr, 3383, 1_000_000), percent_of(Locale::En, 5, 0)], ["2%", "0,3\u{a0}%", "0%"]);
    assert_eq!(too_long(Locale::Fr), "Claude Code a mis trop de temps à répondre.");
}

#[test]
fn the_meter_opens_on_what_fills_the_context_and_asks_for_it() {
    let mut bench = Bench::new();
    assert_eq!(bench.has("button", "Context 2%"), 1);
    bench.press("Context 2%");
    assert_eq!(bench.asked(), [asks("context")]);
    assert_eq!(bench.has("dialog", "Context"), 1);
    bench.must_read(&["24.4K/1M (2%)", "Querying Claude Code…"]);
    bench.pass(61.0);
    bench.must_read(&["Claude Code took too long to answer."]);
    bench.answers(context(24_373));
    bench.must_read(&["Skills", "Loaded when used"]);
    assert!(!bench.reads("took too long"));
    bench.key(Key::Escape);
    assert_eq!(bench.has("dialog", "Context"), 0);
}

#[test]
fn the_meter_of_an_agent_says_what_is_known_without_asking() {
    let spent = json!({ "provider": "codex", "agentCostUsd": 0.5, "context": { "used": 80_000, "max": 100_000 } });
    let mut bench = Bench::on(session(spent));
    bench.press("Context 80%");
    assert_eq!(bench.asked(), Vec::<Value>::new());
    bench.must_read(&["80K/100K (80%)", "$0.50"]);
    assert!(!bench.reads("Querying Claude Code…"));
}

#[test]
fn a_session_that_goes_takes_what_was_open_with_it() {
    let mut bench = Bench::new();
    bench.press("Context 2%");
    bench.says(json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!(bench.has("dialog", "Context"), 0);
    assert!(bench.rt.state.claude_views.open.is_none());
}
