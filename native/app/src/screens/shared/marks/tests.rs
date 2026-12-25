use atrium_core::help::format;
use atrium_core::protocol::{
    AddedAgent, CacheCostStyle, CacheTtlChoice, ChecksState, LibraryAgent, Machine, MachineState, Preferences, PullRequestLink, PullRequestState, Quota, QuotaWindow, Session,
    SessionState, TeamMember,
};
use atrium_core::state::State;
use atrium_core::state::list::labels;
use atrium_core::state::list::queue::Seen;
use atrium_core::state::list::status::Status;
use atrium_core::state::thread::cache::{CachePrefs, cache_cost_text, cache_view};
use atrium_core::words::{self, t};
use rune::runtime::ElementInfo;
use rune::{AppSpec, Cx, El, Env, Key, Runtime, TextEdit, col, row};
use serde_json::{Value, json};

use super::*;
use crate::icons::marks::MarkSize;
use crate::kit::over;
use crate::theme::{Theme, sizes};

#[derive(Default)]
pub struct Desk {
    pub theme: Theme,
    pub session: Session,
    pub state: State,
    pub preferences: Option<Preferences>,
    pub hidden: usize,
    pub cut_short: Vec<String>,
    pub lit: bool,
    pub edit: TextEdit,
    pub now: f64,
    pub cache_open: bool,
    pub pull_requests: Vec<PullRequestLink>,
    pub pr_open: bool,
    pub presses: Vec<String>,
    pub quota: Option<Quota>,
    pub quota_open: bool,
    pub chosen: Option<String>,
    pub agent_open: bool,
    pub model_open: bool,
    pub model: String,
    pub model_provider: String,
}

pub type Drawn = fn(&Desk, &mut Cx<Desk>) -> El;

pub struct Bench {
    pub rt: Runtime<Desk>,
}

impl Bench {
    pub fn of(desk: Desk, view: Drawn) -> Self {
        Self::sized(desk, (600.0, 800.0), view)
    }

    pub fn sized(desk: Desk, window: (f32, f32), view: Drawn) -> Self {
        words::follow(Some("en"));
        let mut spec = AppSpec::<Desk>::without_init("Marks", window, view);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(desk).headless_runtime(window, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut bench = Self { rt };
        bench.draw();
        bench
    }

    pub fn draw(&mut self) {
        for _ in 0..6 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    pub fn find(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    pub fn element(&self, key: &str) -> ElementInfo {
        self.find(key).unwrap_or_else(|| panic!("{key} is not drawn"))
    }

    pub fn click(&mut self, key: &str) {
        let [x, y, width, height] = self.element(key).rect;
        self.rt.pointer_move(x + width / 2.0, y + height / 2.0);
        self.rt.pointer_down(x + width / 2.0, y + height / 2.0);
        self.rt.pointer_up(x + width / 2.0, y + height / 2.0);
        self.draw();
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
        self.draw();
    }

    pub fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    pub fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    pub fn keyed(&self, key: &str) -> Value {
        fn walk(node: &Value, key: &str) -> Option<Value> {
            if node["key"].as_str() == Some(key) {
                return Some(node.clone());
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, key))
        }
        walk(&self.tree(), key).unwrap_or_else(|| panic!("no element {key:?} in {:#}", self.tree()))
    }

    pub fn heard(&self, role: &str, name: &str) -> Value {
        fn walk(node: &Value, role: &str, name: &str) -> Option<Value> {
            if node["role"] == role && node["name"].as_str().unwrap_or_default() == name {
                return Some(node.clone());
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, role, name))
        }
        walk(&self.tree(), role, name).unwrap_or_else(|| panic!("no {role} {name:?} in {:#}", self.tree()))
    }

    pub fn named(&self, name: &str) -> bool {
        fn walk(node: &Value, name: &str) -> bool {
            node["name"].as_str() == Some(name) || node["children"].as_array().into_iter().flatten().any(|child| walk(child, name))
        }
        walk(&self.tree(), name)
    }
}

fn session() -> Session {
    Session { id: "s".into(), name: "session-name".into(), title: Some("A session title".into()), state: SessionState::Work, busy_since: Some(1.0), ..Session::default() }
}

fn faces(desk: &Desk, cx: &mut Cx<Desk>) -> El {
    let theme = &desk.theme;
    let session = &desk.session;
    let seen = Seen::new();
    let long = "a-very-long-agent-name-that-must-be-cut".to_owned();
    let preferences = Preferences { agents: Some(vec![AddedAgent { id: "acp-long".into(), name: long, command: None, on: true, model: String::new() }]), ..Preferences::default() };
    let mut provider_session = session.clone();
    provider_session.provider = Some("acp-long".into());
    let tags = vec!["a-very-long-tag-that-must-be-cut".to_owned(), "PDF".into(), "Urgent".into(), "Review".into()];
    let title = session_title("title", session, sizes::STRONG, theme.colors.text, desk.lit, cx);
    let fitted = fit_tags("fit", &tags, desk.hidden, &desk.cut_short, theme, cx, |desk: &mut Desk, hidden, cut, tx| {
        if (desk.hidden, &desk.cut_short) != (hidden, &cut) {
            desk.hidden = hidden;
            desk.cut_short = cut;
            tx.instant();
        }
    });
    col()
        .key("faces")
        .w_full()
        .h_full()
        .gap(8.0)
        .items_start()
        .child(session_face("face", "QA", &[], MarkSize::Md, false, Some("Quality"), theme))
        .child(session_face("script", "anything", &[], MarkSize::Sm, true, Some("Run"), theme))
        .child(status_pin("working", Some(Status::Working), false, None, false, theme))
        .child(status_pin("waiting", Some(Status::Permission), false, None, true, theme))
        .child(status_pin("resting", None, true, None, false, theme))
        .child(session_pin("session-pin", session, &seen, false, None, true, theme))
        .child(row().key("title-row").w(220.0).child(title))
        .children(provider_chip("provider", &provider_session, Some(&preferences), theme))
        .child(tag_chips("tags", &tags, true, theme))
        .child(row().key("fit-row").w(220.0).child(fitted))
        .child(snippet("snippet", "A😀foundZ", 3, 5, sizes::BODY, theme.colors.text, theme))
}

#[test]
fn faces_name_the_agent_and_a_script_step() {
    let bench = Bench::of(Desk { session: session(), ..Desk::default() }, faces);
    bench.heard("image", "Quality");
    bench.heard("image", "Run");
}

#[test]
fn an_agent_is_lit_as_its_name_says_and_a_script_keeps_its_icon() {
    let drawn = |name: &'static str, script: bool| {
        thread_local!(static ASKED: std::cell::Cell<(&'static str, bool)> = const { std::cell::Cell::new(("", false)) });
        ASKED.set((name, script));
        let bench = Bench::of(Desk::default(), |_, _| {
            let (name, script) = ASKED.get();
            row().items_start().child(session_face("face", name, &[], MarkSize::Md, script, None, &Theme::default()))
        });
        assert_eq!(bench.element("face").rect[2..], [28.0, 28.0]);
        format!("{:?}", bench.rt.instances())
    };
    // one role and one colour: only the side of the light tells them apart
    assert_ne!(drawn("Docs link check", false), drawn("Nightly end-to-end tests", false));
    assert_eq!(drawn("Pico", false), drawn("Pico", false));
    assert_eq!(drawn("Docs link check", true), drawn("Pico", true));
}

#[test]
fn a_status_alone_is_an_icon_with_its_words() {
    let bench = Bench::of(Desk::default(), |_, _| {
        let theme = Theme::default();
        let all = [Status::Working, Status::Compacting, Status::Paused, Status::Permission, Status::Question, Status::Finished, Status::Error];
        row().children(all.into_iter().enumerate().map(|(at, status)| status_mark(&format!("mark-{at}"), status, &format!("state {at}"), &theme)))
    });
    for at in 0..7 {
        bench.heard("image", &format!("state {at}"));
        assert_eq!(bench.element(&format!("mark-{at}")).rect[2..], [14.0, 14.0]);
    }
}

fn team_page(_: &Desk, _: &mut Cx<Desk>) -> El {
    let member: TeamMember =
        serde_json::from_value(json!({ "name": "Reviewer", "agent": "a", "job": "Quality", "command": "review", "script": { "command": "npm test" } })).expect("a member");
    let agent: LibraryAgent = serde_json::from_value(json!({ "id": "a", "name": "Reviewer", "role": "audit" })).expect("an agent");
    col().items_start().child(team_face("team", "Reviewer", &[member], &[agent], None, MarkSize::Md, Some("Reviewer"), &Theme::default()))
}

#[test]
fn a_team_face_reads_its_member_and_library_agent() {
    let bench = Bench::of(Desk::default(), team_page);
    bench.heard("image", "Reviewer");
    assert_eq!(bench.element("team").rect[2], 28.0);
}

#[test]
fn status_marks_say_working_waiting_and_resting() {
    let bench = Bench::of(Desk { session: session(), ..Desk::default() }, faces);
    bench.heard("image", t().session.states.work);
    bench.heard("image", t().session.states.attention.permission);
    bench.heard("image", t().composer.composer.resting);
    bench.heard("image", t().session.states.work);
    assert_eq!(bench.element("waiting").rect[2], 36.0);
    assert_eq!(bench.element("working").rect[2], 20.0);
}

#[test]
fn a_provider_chip_uses_the_custom_name_and_gives_way_at_220_points() {
    let bench = Bench::sized(Desk { session: session(), ..Desk::default() }, (220.0, 800.0), faces);
    let name = "a-very-long-agent-name-that-must-be-cut";
    bench.heard("image", &(t().composer.composer.on_provider)(name));
    let [_, _, width, _] = bench.element("provider").rect;
    assert!((36.0..=144.0).contains(&width), "{width}");
    let mut claude = session();
    claude.provider = None;
    assert!(provider_chip("none", &claude, None, &Theme::default()).is_none());
}

#[test]
fn a_session_title_falls_back_to_its_name_and_stays_in_its_row() {
    let bench = Bench::sized(Desk { session: session(), ..Desk::default() }, (220.0, 800.0), faces);
    assert!(bench.named("A session title"));
    assert!(bench.element("title").rect[2] <= 220.0);
    let mut desk = Desk { session: session(), ..Desk::default() };
    desk.session.title = None;
    let bench = Bench::sized(desk, (220.0, 800.0), faces);
    assert!(bench.named("session-name"));
}

#[test]
fn short_and_fitted_tags_keep_their_names_and_cut_at_220_points() {
    let bench = Bench::sized(Desk { session: session(), ..Desk::default() }, (220.0, 800.0), faces);
    assert!(bench.find("tags-more").is_some(), "short tags show +2");
    assert!(bench.named("Urgent, Review"));
    let widths: Vec<f32> = (0..4).map(|at| bench.element(&format!("fit-measure-{at}")).rect[2]).collect();
    assert_eq!(bench.rt.state.hidden, 2, "only the first long tag and PDF fit at 220 points: {widths:?}, more {:?}", bench.element("fit-measure-more").rect);
    assert_eq!(bench.rt.state.cut_short, ["a-very-long-tag-that-must-be-cut"]);
    assert!(bench.find("fit-1").is_some(), "PDF stays whole");
    assert!(bench.find("fit-2").is_none(), "Urgent is in +2");
    assert!(bench.find("fit-more").is_some());
    assert!(bench.element("fit").rect[2] <= 220.0);
    assert!(bench.named("a-very-long-tag-that-must-be-cut"));
}

#[test]
fn a_snippet_marks_the_utf16_range() {
    let bench = Bench::of(Desk { session: session(), ..Desk::default() }, faces);
    assert!(bench.named("A😀foundZ"));
}

fn found(_: &Desk, _: &mut Cx<Desk>) -> El {
    let words = "before ".repeat(12) + "found" + &" after".repeat(12);
    col().items_start().child(row().w(220.0).child(snippet("snippet", &words, 84, 5, sizes::BODY, Theme::default().colors.text, &Theme::default())))
}

#[test]
fn a_long_snippet_runs_on_as_one_paragraph() {
    let bench = Bench::of(Desk::default(), found);
    let [_, _, width, height] = bench.element("snippet").rect;
    // twelve times "before" beside twelve times "after" would be two narrow columns, twice as tall
    assert!(width <= 220.0 && height <= 8.0 * 20.0, "{width} x {height}");
}

fn tags_in(room: f32) -> Bench {
    fn page(desk: &Desk, cx: &mut Cx<Desk>) -> El {
        let tags = ["a-very-long-tag-that-must-be-cut".to_owned(), "PDF".into(), "Urgent".into()];
        let fitted = fit_tags("fit", &tags, desk.hidden, &desk.cut_short, &desk.theme, cx, |desk: &mut Desk, hidden, cut, tx| {
            (desk.hidden, desk.cut_short) = (hidden, cut);
            tx.instant();
        });
        col().items_start().child(row().w(desk.now as f32).child(fitted))
    }
    Bench::of(Desk { now: f64::from(room), ..Desk::default() }, page)
}

#[test]
fn a_provider_gives_way_before_the_title_and_neither_when_there_is_room() {
    fn page(desk: &Desk, cx: &mut Cx<Desk>) -> El {
        let session = Session { title: Some("Router work, part 1".into()), provider: Some("codex".into()), ..session() };
        let title = session_title("title", &session, sizes::STRONG, desk.theme.colors.text, false, cx);
        let line = row().w(desk.now as f32).gap(6.0).child(title).children(provider_chip("provider", &session, None, &desk.theme));
        col().items_start().child(line)
    }
    let widths = |room: f64| {
        let bench = Bench::of(Desk { now: room, ..Desk::default() }, page);
        (bench.element("title").rect[2], bench.element("provider").rect[2])
    };
    let (title, provider) = widths(400.0);
    assert!(title < 140.0 && provider > 60.0, "each as wide as its words: {title} {provider}");
    let (cut_title, cut_provider) = widths(f64::from(title) + 6.0 + 45.0);
    assert!((cut_title - title).abs() < 1.5 && (cut_provider - 45.0).abs() < 1.5, "the chip gives way first: {cut_title} {cut_provider}");
    let (cut_title, cut_provider) = widths(120.0);
    assert!((cut_provider - 36.0).abs() < 1.0 && cut_title < title, "then the title: {cut_title} {cut_provider}");
}

/// The sizes are those measured in the page.
#[test]
fn tags_are_as_wide_as_in_the_page_and_the_first_one_gives_way_only_when_alone() {
    let bench = tags_in(400.0);
    let width = |bench: &Bench, key: &str| bench.element(key).rect[2];
    assert!((width(&bench, "fit-0") - 128.0).abs() < 1.0, "{}", width(&bench, "fit-0"));
    assert!((width(&bench, "fit-1") - 46.4).abs() < 1.5, "{}", width(&bench, "fit-1"));
    assert_eq!(bench.rt.state.hidden, 0);
    assert_eq!(bench.rt.state.cut_short, ["a-very-long-tag-that-must-be-cut"], "cut at 128 points even with room left");

    let bench = tags_in(189.0);
    assert_eq!(bench.rt.state.hidden, 2, "the first is not cut further to keep the second");
    assert!((width(&bench, "fit-0") - 128.0).abs() < 1.0);
    assert!((width(&bench, "fit-more") - 26.0).abs() < 2.0, "{}", width(&bench, "fit-more"));

    let bench = tags_in(94.0);
    assert_eq!(bench.rt.state.hidden, 2);
    assert!(width(&bench, "fit-0") < 70.0, "{}", width(&bench, "fit-0"));
}

fn cache_desk(expired: bool, cheap: bool) -> Desk {
    let mut session = session();
    session.cache = Some(
        serde_json::from_value(json!({
            "requests": [{ "at": 0, "model": "claude-opus-5-5", "read": 90000, "write": 5000, "uncached": 1000, "output": 4000, "ttl": "1h" }],
            "totals": { "requests": 1, "read": 90000, "write": 5000, "uncached": 1000, "output": 4000, "rebuilds": 0, "rebuildUsd": 0 }
        }))
        .expect("a cache"),
    );
    let preferences = Preferences {
        cache_timer: Some(true),
        cache_ttl: Some(CacheTtlChoice::Auto),
        cache_cost_limit: Some(if cheap { 1.0 } else { 0.5 }),
        cache_cost_style: Some(CacheCostStyle::Usd),
        ..Preferences::default()
    };
    Desk { session, preferences: Some(preferences), now: if expired { 61.0 * 60_000.0 } else { 60_000.0 }, ..Desk::default() }
}

const MACHINE: &str = "abcd1234";

fn machine_desk(state: &str, seen: Option<f64>) -> Desk {
    let mut store = State::default();
    let hello = json!({
        "t": "hello", "sessions": [], "preferences": { "language": "en", "timeFormat": "24h" },
        "machines": [{ "id": MACHINE, "name": "Studio", "state": state, "seenAt": seen }]
    });
    let message = atrium_core::protocol::parse(&hello.to_string()).expect("a message");
    let _ = store.hear(&message);
    let mut session = session();
    session.machine = Some(MACHINE.into());
    Desk { session, state: store, now: 3_600_000.0, ..Desk::default() }
}

fn offline_text(machine: &Machine) -> Option<String> {
    (machine.state == MachineState::Offline).then(|| machine.seen_at.map(|_| "00:00".to_owned()).unwrap_or_default())
}

fn cache_and_machines(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let theme = &desk.theme;
    let preferences = desk.preferences.as_ref();
    let band = cache_band(
        "cache",
        &desk.session,
        desk.now,
        preferences,
        desk.cache_open,
        theme,
        |_| "00:00".to_owned(),
        |desk: &mut Desk, open, _| {
            desk.cache_open = open;
        },
    );
    col()
        .w_full()
        .h_full()
        .gap(8.0)
        .items_start()
        .children(cache_dot("cache-dot", &desk.session, desk.now, preferences, theme))
        .children(band)
        .children(machine_badge("machine", &desk.session, &desk.state.store, true, theme, offline_text))
        .children(machine_offline("machine-offline", &desk.session, &desk.state.store, theme, offline_text))
        .children(machine_away_line("machine-away", &desk.session, &desk.state.store, theme))
}

#[test]
fn a_live_cache_dot_says_the_time_left_and_the_band_opens_its_details() {
    let mut bench = Bench::of(cache_desk(false, false), cache_and_machines);
    let desk = &bench.rt.state;
    let prefs = CachePrefs::of(desk.preferences.as_ref());
    let view = cache_view(desk.session.cache.as_ref(), desk.now, &prefs).expect("a view");
    let expected = (t().session.cache.dot_live)(&format::duration(&labels::Words, view.remaining_ms as i64));
    bench.heard("image", &expected);
    let words = &t().session.cache;
    let cost = |usd: f64| cache_cost_text(usd, view.warm, &prefs.cost_style);
    let next = format!("{} {}", (words.next)(&cost(view.warm)), (words.cold)(&cost(view.cold)));
    let line = [
        (words.left)(&format::countdown(view.remaining_ms as i64)),
        (words.read)(&(t().common.percent)(atrium_core::rules::js::round(view.hit * 100.0))),
        (words.context)(&format::tokens(labels::locale(), view.context)),
        next,
    ]
    .join(" · ");
    let button = bench.keyed("cache-line");
    assert_eq!(button["name"].as_str(), Some(line.as_str()));
    assert_eq!(button["description"].as_str(), Some(words.details));
    assert!(bench.find("cache-details").is_none());
    bench.click("cache-line");
    assert!(bench.rt.state.cache_open);
    assert!(bench.named(t().session.cache.recent));
    assert!(bench.named(t().session.cache.columns.at));
    bench.click("cache-line");
    assert!(!bench.rt.state.cache_open);
    assert!(bench.find("cache-details").is_none());
}

#[test]
fn the_details_of_the_cache_are_a_tight_table_with_its_numbers_on_the_right() {
    let mut desk = cache_desk(false, false);
    desk.cache_open = true;
    let bench = Bench::of(desk, cache_and_machines);
    let [_, _, _, height] = bench.element("cache-table").rect;
    assert!(height <= 48.0, "a line of titles and one request, 22 points each: {height}");
    let (title, number) = (bench.element("cache-title-1").rect, bench.element("cache-cell-0-1").rect);
    assert!((title[0] + title[2] - number[0] - number[2]).abs() < 0.5, "{title:?} {number:?}");
    assert!(bench.element("cache-line").rect[3] <= 22.5, "one line of 22 points");
}

#[test]
fn an_expired_costly_cache_is_amber_and_an_expired_cheap_dot_is_absent() {
    let bench = Bench::of(cache_desk(true, false), cache_and_machines);
    let desk = &bench.rt.state;
    let prefs = CachePrefs::of(desk.preferences.as_ref());
    let view = cache_view(desk.session.cache.as_ref(), desk.now, &prefs).expect("a view");
    let cost = cache_cost_text(view.cold, view.warm, &prefs.cost_style);
    bench.heard("image", &(t().session.cache.dot_expired)(&cost));
    let warning = (t().session.cache.rewrite)(&format::tokens(labels::locale(), view.context), &cost);
    assert_eq!(bench.keyed("cache-line")["name"].as_str(), Some(warning.as_str()));

    let cheap = cache_desk(true, true);
    assert!(cache_dot("cheap", &cheap.session, cheap.now, cheap.preferences.as_ref(), &cheap.theme).is_none());
    assert!(
        cache_band("cheap-band", &cheap.session, cheap.now, cheap.preferences.as_ref(), false, &cheap.theme, |_| "00:00".to_owned(), |_: &mut Desk, _, _| {}).is_some(),
        "the band still explains the expired cache"
    );
}

#[test]
fn a_cache_mark_is_absent_when_the_timer_is_off() {
    let mut desk = cache_desk(false, false);
    desk.preferences.as_mut().expect("preferences").cache_timer = Some(false);
    assert!(cache_dot("off", &desk.session, desk.now, desk.preferences.as_ref(), &desk.theme).is_none());
    assert!(cache_band("off-band", &desk.session, desk.now, desk.preferences.as_ref(), false, &desk.theme, |_| "00:00".to_owned(), |_: &mut Desk, _, _| {}).is_none());
}

#[test]
fn a_machine_badge_distinguishes_online_offline_and_offline_since() {
    let online = Bench::of(machine_desk("online", None), cache_and_machines);
    assert!(online.named("Studio"));
    assert!(online.find("machine-offline").is_none());
    assert!(online.find("machine-away").is_none());

    let offline = Bench::of(machine_desk("offline", None), cache_and_machines);
    offline.heard("status", t().session.machine.offline);
    offline.heard("status", &(t().session.machine.away)("Studio"));

    let desk = machine_desk("offline", Some(0.0));
    let expected = (t().session.machine.offline_since)("00:00");
    let bench = Bench::of(desk, cache_and_machines);
    assert!(bench.named(&expected));
    assert!(bench.find("machine-offline").is_some());
}

#[test]
fn a_machine_is_said_in_words_with_since_when_it_is_away() {
    words::follow(Some("en"));
    let said = |state, seen| {
        let desk = machine_desk(state, seen);
        machine_text(&desk.state.store.machine(MACHINE).expect("a machine").listed, offline_text)
    };
    let words = &t().session.machine;
    let on = (words.on)("Studio");
    assert_eq!(said("online", None), on);
    assert_eq!(said("offline", None), format!("{on}, {}", words.offline));
    assert_eq!(said("offline", Some(0.0)), format!("{on}, {}", (words.offline_since)("00:00")));
}

#[test]
fn the_machine_of_a_list_row_keeps_room_for_its_name() {
    fn page(desk: &Desk, _: &mut Cx<Desk>) -> El {
        let badge = machine_badge("machine", &desk.session, &desk.state.store, false, &desk.theme, offline_text);
        col().items_start().child(row().w(120.0).child(row().w(110.0).shrink()).children(badge))
    }
    let bench = Bench::of(machine_desk("offline", None), page);
    assert!((bench.element("machine").rect[2] - 56.0).abs() < 0.5, "{:?}", bench.element("machine").rect);
    assert!(bench.keyed("machine")["name"].as_str().is_some_and(|said| said.contains(t().session.machine.offline)), "the state is still said");
}

#[test]
fn a_view_of_a_session_says_when_its_machine_is_away() {
    fn page(desk: &Desk, _: &mut Cx<Desk>) -> El {
        row().children(away_note("away", desk.session.machine.as_deref(), None, &desk.state.store, &desk.theme))
    }
    let bench = Bench::of(machine_desk("offline", None), page);
    assert!(bench.named(&(t().focus.machine_away)("Studio")));
    let here = Bench::of(Desk { session: session(), ..Desk::default() }, page);
    assert!(here.find("away").is_none(), "this computer is never away");
}

fn pull_requests() -> Vec<PullRequestLink> {
    vec![
        PullRequestLink {
            number: 12,
            url: "https://example.com/acme/app/pull/12".into(),
            title: "A first change".into(),
            repo: "acme/app".into(),
            state: PullRequestState::Open,
            checks: ChecksState::Success,
            watched: true,
            ..PullRequestLink::default()
        },
        PullRequestLink {
            number: 13,
            url: "https://example.com/acme/app/pull/13".into(),
            title: "A latest change".into(),
            repo: "acme/app".into(),
            state: PullRequestState::Draft,
            checks: ChecksState::Pending,
            watched: true,
            ..PullRequestLink::default()
        },
    ]
}

fn pr_page(desk: &Desk, cx: &mut Cx<Desk>) -> El {
    let theme = &desk.theme;
    let mut layer = vec![];
    let pill = pull_request_pill(
        "pr-pill",
        &desk.pull_requests,
        desk.pr_open,
        theme,
        cx,
        &mut layer,
        |desk: &mut Desk, open, _| desk.pr_open = open,
        |desk: &mut Desk, url, unlink, _| desk.presses.push(format!("{url}:{unlink}")),
    );
    over(col().w_full().h_full().gap(8.0).items_start().children(pull_request_mark("pr-mark", &desk.pull_requests, false, theme)).children(pill), layer)
}

#[test]
fn a_pull_request_mark_names_the_latest_state_checks_and_other_count() {
    let desk = Desk { pull_requests: pull_requests(), ..Desk::default() };
    let bench = Bench::of(desk, pr_page);
    let words = &t().session.pull_requests;
    let expected = (words.mark)(13.0, words.states.draft, words.checks.pending, 1.0);
    bench.heard("image", &expected);
    assert!(bench.find("pr-mark-number").is_none(), "the list keeps only the icons");
    assert!(bench.find("pr-pill-number").is_some(), "the pill keeps the number");
    let numbered =
        Bench::of(Desk { pull_requests: pull_requests(), ..Desk::default() }, |desk, _| row().children(pull_request_mark("pr-mark", &desk.pull_requests, true, &desk.theme)));
    assert!(numbered.find("pr-mark-number").is_some() && numbered.find("pr-mark-more").is_some(), "alone on its line, it has them");
    assert!(pull_request_mark("empty", &[], false, &Theme::default()).is_none());
}

#[test]
fn the_pull_request_pill_opens_in_reverse_order_and_closes_with_escape() {
    let mut bench = Bench::of(Desk { pull_requests: pull_requests(), ..Desk::default() }, pr_page);
    bench.click("pr-pill-trigger");
    assert!(bench.rt.state.pr_open);
    assert!(bench.find("pr-pill-menu").is_some());
    let latest = bench.element("pr-pill-row-13").rect[1];
    let older = bench.element("pr-pill-row-12").rect[1];
    assert!(latest < older, "the latest pull request comes first");
    bench.key(Key::Escape);
    assert!(!bench.rt.state.pr_open);
    assert!(bench.find("pr-pill-menu").is_none());
}

#[test]
fn the_pull_request_menu_grows_with_its_titles_up_to_a_limit() {
    let width = |title: &str| {
        let mut list = pull_requests();
        list[1].title = title.into();
        let bench = Bench::of(Desk { pull_requests: list, pr_open: true, ..Desk::default() }, pr_page);
        bench.element("pr-pill-content").rect[2]
    };
    assert!((width("Short") - 384.0).abs() < 12.0, "{}", width("Short"));
    assert!((width(&"A very long title ".repeat(9)) - 512.0).abs() < 12.0, "{}", width(&"A very long title ".repeat(9)));
}

#[test]
fn the_pull_request_menu_opens_links_and_stops_watching_or_unlinks() {
    let mut bench = Bench::of(Desk { pull_requests: pull_requests(), ..Desk::default() }, pr_page);
    bench.click("pr-pill-trigger");
    bench.click("pr-pill-open-13");
    assert!(!bench.rt.state.pr_open, "opening a link closes the menu");
    bench.click("pr-pill-trigger");
    bench.click("pr-pill-unwatch-12");
    bench.click("pr-pill-unlink-12");
    assert_eq!(bench.rt.state.presses, ["https://example.com/acme/app/pull/12:false", "https://example.com/acme/app/pull/12:true"]);
}

#[test]
fn the_pill_is_as_low_as_the_chips_beside_it() {
    let bench = Bench::of(Desk { pull_requests: pull_requests(), ..Desk::default() }, pr_page);
    let [_, _, width, height] = bench.element("pr-pill-trigger").rect;
    assert_eq!(height, 20.0);
    assert!((width - 93.0).abs() < 3.0, "{width}");
}

fn quota() -> Quota {
    Quota {
        five_hour: Some(0.5),
        resets_at: Some(4_000_000.0),
        windows: vec![
            QuotaWindow { name: "five_hour".into(), utilization: 0.5, resets_at: Some(4_000_000.0) },
            QuotaWindow { name: "seven_day".into(), utilization: 0.85, resets_at: Some(5_000_000.0) },
        ],
        seen_at: None,
    }
}

fn quota_desk() -> Desk {
    let mut state = State::default();
    let hello = json!({
        "t": "hello",
        "sessions": [{ "id": "s", "name": "s", "state": "wait", "provider": "codex" }],
        "preferences": { "language": "en", "defaultProvider": "codex" },
        "workerStatus": { "codex": "ready" },
        "workerDetails": { "codex": { "limits": [{ "percent": 95.0, "windowMinutes": 300.0, "resetsAt": 9000000000000.0 }] } }
    });
    let message = atrium_core::protocol::parse(&hello.to_string()).expect("a message");
    let _ = state.hear(&message);
    Desk { state, quota: Some(quota()), ..Desk::default() }
}

fn meters(desk: &Desk, cx: &mut Cx<Desk>) -> El {
    let theme = &desk.theme;
    let mut layer = vec![];
    let quota = quota_meter(
        "quota",
        desk.quota.as_ref(),
        &desk.state.store,
        desk.now,
        desk.quota_open,
        theme,
        cx,
        &mut layer,
        |at, _| format!("at {at}"),
        |desk: &mut Desk, open, _| desk.quota_open = open,
    );
    over(
        col()
            .w_full()
            .h_full()
            .gap(8.0)
            .items_start()
            .child(account_meter("account-none", "Five hours", None, None, false, theme))
            .child(account_meter("account-mid", "Five hours", Some(70.0), None, true, theme))
            .child(account_meter("account-high", "Week", Some(90.0), Some("limit reached"), true, theme))
            .child(quota_ring("ring", "five_hour", 0.937, None, theme))
            .children(quota),
        layer,
    )
}

#[test]
fn an_account_meter_shows_a_dash_percent_and_the_limit_in_words() {
    let bench = Bench::of(Desk::default(), meters);
    bench.heard("meter", "Five hours -");
    bench.heard("meter", "Five hours 70 %");
    bench.heard("meter", "Week limit reached");
    assert_eq!(bench.keyed("account-mid")["range"][0].as_f64(), Some(70.0));
    assert_eq!(bench.keyed("account-high")["range"][0].as_f64(), Some(90.0));
}

#[test]
fn a_quota_ring_clamps_and_says_its_percentage() {
    let bench = Bench::of(Desk::default(), meters);
    let expected = format!("{} {}", atrium_core::state::accounts::windows::quota_window_name("five_hour"), (t().common.percent)(94.0));
    bench.heard("image", &expected);
    assert_eq!(bench.element("ring").rect[2], 28.0);
}

#[test]
fn a_quota_reset_empties_the_window_that_has_restarted() {
    let mut reported = quota();
    reported.resets_at = Some(1_000.0);
    reported.windows[0].resets_at = Some(1_000.0);
    reported.windows[1].resets_at = Some(1_500_000_000_000.0);
    let live = live_quota(&reported, 2_000_000_000_000.0);
    assert_eq!(live.five_hour, Some(0.0));
    assert_eq!(live.windows[0].utilization, 0.0);
    assert_eq!(live.windows[1].utilization, 0.0);
    reported.windows[1].resets_at = Some(2_500_000_000_000.0);
    assert_eq!(live_quota(&reported, 2_000_000_000_000.0).windows[1].utilization, 0.85);
}

fn point(bench: &mut Bench, key: &str) {
    let [x, y, width, height] = bench.element(key).rect;
    bench.rt.pointer_move(x + width / 2.0, y + height / 2.0);
    bench.draw();
}

/// Longer than the pointer may take from the rings to what they open.
fn leave(bench: &mut Bench) {
    bench.rt.pointer_move(590.0, 790.0);
    for _ in 0..30 {
        bench.draw();
    }
}

#[test]
fn the_rings_stand_in_the_rail_and_the_agents_leave_a_narrow_window() {
    let wide = Bench::sized(quota_desk(), (1440.0, 900.0), meters);
    let ring = |key: &str| wide.element(key).rect;
    assert_eq!(ring("quota-five")[2], 32.0);
    assert_eq!(ring("quota-longer")[1] - ring("quota-five")[1], 34.0, "one under the other");
    assert_eq!(ring("quota-agent-codex")[1] - ring("quota-longer")[1], 34.0);
    assert_eq!(wide.element("quota-button").rect[2], 36.0);

    let narrow = Bench::sized(quota_desk(), (900.0, 900.0), meters);
    assert!(narrow.find("quota-agent-codex").is_none());
    assert!(narrow.find("quota-longer").is_some());

    let low = Bench::sized(quota_desk(), (1440.0, 540.0), meters);
    assert_eq!(low.element("quota-five").rect[2], 26.0);
}

#[test]
fn the_details_of_the_usage_open_under_the_pointer_and_stay_while_it_reads_them() {
    let mut bench = Bench::sized(quota_desk(), (1440.0, 900.0), meters);
    assert!(bench.find("quota-details").is_none());
    point(&mut bench, "quota-button");
    assert!(bench.rt.state.quota_open);
    assert!(bench.named(&(t().common.quota.resets_at)("at 4000000")));
    let (rings, details) = (bench.element("quota-button").rect, bench.element("quota-details").rect);
    assert!(details[0] >= rings[0] + rings[2], "beside the rail: {rings:?} {details:?}");
    point(&mut bench, "quota-details");
    for _ in 0..30 {
        bench.draw();
    }
    assert!(bench.rt.state.quota_open, "read under the pointer");
    leave(&mut bench);
    assert!(!bench.rt.state.quota_open);
}

#[test]
fn the_details_of_the_usage_open_from_the_keyboard_and_escape_closes_them() {
    let mut bench = Bench::sized(quota_desk(), (1440.0, 900.0), meters);
    bench.key(Key::Tab);
    assert!(bench.rt.state.quota_open);
    bench.key(Key::Escape);
    assert!(!bench.rt.state.quota_open);
}

#[test]
fn a_longer_quota_window_under_eighty_percent_is_not_added() {
    let mut desk = quota_desk();
    desk.quota.as_mut().expect("quota").windows[1].utilization = 0.79;
    let bench = Bench::sized(desk, (1440.0, 900.0), meters);
    assert!(bench.find("quota-longer").is_none());
}

fn agent_desk() -> Desk {
    let mut state = State::default();
    let hello = json!({
        "t": "hello", "sessions": [],
        "preferences": {
            "language": "en", "geminiWorker": false,
            "agents": [{ "id": "acp-goose", "name": "Goose", "on": true }]
        },
        "workerStatus": { "codex": "ready", "gemini": "ready", "acp-goose": "ready" },
        "workerDetails": { "codex": { "models": [{ "id": "fast", "name": "Fast" }, { "id": "slow", "name": "" }] } }
    });
    let message = atrium_core::protocol::parse(&hello.to_string()).expect("a message");
    let _ = state.hear(&message);
    Desk { state, model_provider: "codex".into(), model: "fast".into(), ..Desk::default() }
}

fn agent_page(desk: &Desk, _: &mut Cx<Desk>) -> El {
    let theme = &desk.theme;
    let store = &desk.state.store;
    let choices = agent_choices(store, None, desk.chosen.as_deref());
    let models = agent_models(store, None, &desk.model_provider);
    let mut layer = vec![];
    let select = agent_select(
        "agent",
        &choices,
        store.preferences(),
        desk.chosen.as_deref(),
        desk.agent_open,
        theme,
        &mut layer,
        |desk: &mut Desk, open, _| desk.agent_open = open,
        |desk: &mut Desk, chosen, _| desk.chosen = chosen,
    );
    let model = agent_model(
        "model",
        &models,
        &desk.model,
        desk.model_open,
        &desk.edit,
        theme,
        &mut layer,
        |desk: &mut Desk| &mut desk.edit,
        |desk: &mut Desk, open, _| desk.model_open = open,
        |desk: &mut Desk, chosen, _| desk.model = chosen.to_owned(),
        |desk: &mut Desk, _| desk.model = desk.edit.text.clone(),
    );
    over(col().w_full().h_full().gap(8.0).items_start().child(select).child(model), layer)
}

#[test]
fn agent_choices_are_on_and_signed_in_with_the_chosen_one_kept() {
    let desk = agent_desk();
    assert_eq!(agent_choices(&desk.state.store, None, None), ["codex", "acp-goose"]);
    assert_eq!(agent_choices(&desk.state.store, None, Some("gemini")), ["codex", "gemini", "acp-goose"]);
    assert!(offers_agents(&desk.state.store, None, None));
    assert!(!offers_agents(&State::default().store, None, None));
}

#[test]
fn the_agent_select_chooses_an_agent_and_claude_by_keyboard() {
    let mut bench = Bench::of(agent_desk(), agent_page);
    bench.click("agent-trigger");
    assert!(bench.rt.state.agent_open);
    bench.click("agent-option-acp-goose");
    assert_eq!(bench.rt.state.chosen.as_deref(), Some("acp-goose"));
    assert!(!bench.rt.state.agent_open);
    bench.click("agent-trigger");
    bench.click("agent-option-claude");
    assert_eq!(bench.rt.state.chosen, None);
}

#[test]
fn the_model_select_keeps_a_typed_value_and_uses_the_id_when_a_name_is_empty() {
    let mut desk = agent_desk();
    desk.model = "typed".into();
    let mut bench = Bench::of(desk, agent_page);
    bench.click("model-trigger");
    assert!(bench.find("model-option-typed").is_some());
    assert!(bench.named("slow"));
    bench.click("model-option-fast");
    assert_eq!(bench.rt.state.model, "fast");
    assert!(!bench.rt.state.model_open);
}

#[test]
fn a_free_model_is_trimmed_and_limited_to_eighty_utf16_units() {
    let mut desk = agent_desk();
    desk.model_provider = "acp-goose".into();
    desk.model = "  fast  ".into();
    desk.edit = TextEdit::new("  fast  ");
    let mut bench = Bench::of(desk, agent_page);
    bench.click("model");
    bench.key(Key::End);
    bench.types("x");
    assert_eq!(bench.rt.state.edit.text, "fast  x");
    assert_eq!(bench.rt.state.model, "fast  x");

    let mut desk = agent_desk();
    desk.model_provider = "acp-goose".into();
    desk.model = "x".repeat(79);
    desk.edit = TextEdit::new(&desk.model);
    let mut bench = Bench::of(desk, agent_page);
    bench.click("model");
    bench.key(Key::End);
    bench.types("ab");
    assert_eq!(atrium_core::rules::js::len(&bench.rt.state.edit.text), 80);
    assert!(!bench.rt.state.edit.text.ends_with('b'));
}

#[test]
fn scope_checks_combine_the_window_and_the_sessions_machine() {
    let plain = State::default();
    assert!(can(&plain.store, "send", None));
    assert!(can_set(&plain.store, "roots"));
    assert!(!is_limited(&plain.store));

    let mut state = State::default();
    let hello = json!({
        "t": "hello", "sessions": [],
        "device": { "id": "phone", "name": "Phone", "scope": { "messages": ["send", "shell", "preferences"], "preferences": ["windowStyle"], "full": false } },
        "machines": [{ "id": MACHINE, "name": "Studio", "state": "online" }]
    });
    let message = atrium_core::protocol::parse(&hello.to_string()).expect("a message");
    let _ = state.hear(&message);
    let snapshot = json!({
        "t": "machine", "id": MACHINE, "sessions": [],
        "hello": { "device": { "scope": { "messages": ["send"], "preferences": [] } } }
    });
    let message = atrium_core::protocol::parse(&snapshot.to_string()).expect("a message");
    let _ = state.hear(&message);
    assert!(can(&state.store, "send", Some(MACHINE)));
    assert!(!can(&state.store, "shell", Some(MACHINE)), "the machine refuses what the window allows");
    assert!(can(&state.store, "shell", None));
    assert!(can_now(&state.store, "send", None));
    assert!(!can(&state.store, "saveKey", None));
    assert!(can_set(&state.store, "windowStyle"));
    assert!(!can_set(&state.store, "roots"));
    assert!(is_limited(&state.store));
}
