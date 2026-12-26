use serde_json::{Value, json};

use super::*;
use crate::protocol::{AccountsBrowser, BrowserFormat, Event, Logged, SubagentInfo};
use crate::state::State;
use crate::state::layout::{Point, Rect, Size};
use crate::state::workspace::testing::{MACHINE, THERE, connected, hear, machines, with_machine};

const BOX: Rect = Rect { left: 100.0, top: 50.0, width: 800.0, height: 600.0 };
const PAGE: Size = Size { width: 1280.0, height: 800.0 };
const VIEW: Size = Size { width: 400.0, height: 300.0 };

fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

fn act(seq: u64, tool: &str, who: &str) -> Logged {
    Logged { seq, at: 0.0, ev: Event::Act { who: who.into(), id: seq.to_string(), tool: tool.into(), detail: String::new() } }
}

fn done(seq: u64, of: u64) -> Logged {
    Logged { seq, at: 0.0, ev: Event::ActDone { who: "chef".into(), id: of.to_string(), ok: true, output: None, quiet: false } }
}

fn finished(tool: u64, name: &str, who: &str) -> Vec<Logged> {
    vec![act(tool, name, who), done(tool + 100, tool)]
}

fn turn(seq: u64) -> Logged {
    Logged { seq, at: 0.0, ev: Event::End { ok: true, text: String::new(), ms: 1.0, stopped: None } }
}

/// finds the point of the page under the pointer, the picture centred in its box
#[test]
fn finds_the_point_of_the_page_under_the_pointer() {
    // 800 wide: the picture is 800 × 500, with 50 px bands above and under it
    assert_eq!(picture_fraction(BOX, PAGE, at(500.0, 350.0)), Some(at(0.5, 0.5)));
    assert_eq!(picture_fraction(BOX, PAGE, at(100.0, 100.0)), Some(at(0.0, 0.0)));
}

/// finds nothing over a band, nor before the first picture
#[test]
fn finds_nothing_over_a_band() {
    assert_eq!(picture_fraction(BOX, PAGE, at(500.0, 60.0)), None);
    assert_eq!(picture_fraction(BOX, Size { width: 0.0, height: 0.0 }, at(500.0, 350.0)), None);
}

/// knows the tools of a Playwright server, whatever its name
#[test]
fn knows_the_tools_of_a_playwright_server() {
    assert!(is_browser_tool("mcp__playwright__browser_click"));
    assert!(is_browser_tool("mcp__web__browser_navigate"));
    assert!(!is_browser_tool("Bash"));
    assert!(!is_browser_tool("mcp__posthog__exec"));
    assert!(!is_browser_tool("mcp__browser_click"), "no server named");
}

/// sums the modifier keys as CDP counts them
#[test]
fn sums_the_modifier_keys() {
    assert_eq!(modifiers_of(false, false, true, true), 12);
    assert_eq!(modifiers_of(true, true, false, false), 3);
}

/// says so from its last tool of the turn, even between two calls
#[test]
fn says_so_from_its_last_tool_of_the_turn() {
    assert!(drives_browser(&[finished(1, "Bash", "chef"), finished(2, "mcp__playwright__browser_click", "chef")].concat()));
    assert!(!drives_browser(&[finished(1, "mcp__playwright__browser_click", "chef"), finished(2, "Edit", "chef")].concat()));
}

/// not once the turn is over, nor for a sub-agent’s tools
#[test]
fn not_once_the_turn_is_over() {
    assert!(!drives_browser(&[finished(1, "mcp__playwright__browser_click", "chef"), vec![turn(200)]].concat()));
    assert!(!drives_browser(&[finished(1, "Bash", "chef"), finished(2, "mcp__playwright__browser_click", "agent-1")].concat()));
}

/// tells which tool, the session’s or a tester’s, and what it does
#[test]
fn tells_which_tool_and_what_it_does() {
    let events = [finished(1, "mcp__playwright__browser_navigate", "chef"), finished(2, "mcp__playwright__browser_type", "agent-1"), finished(3, "Bash", "agent-2")].concat();
    assert_eq!(browser_tool(&events, None), Some("mcp__playwright__browser_navigate"));
    assert_eq!(browser_tool(&events, Some("agent-1")), Some("mcp__playwright__browser_type"));
    assert_eq!(browser_tool(&events, Some("agent-2")), None);
    assert_eq!(browser_action_of("mcp__shared-browser__browser_take_screenshot"), "take_screenshot");
}

/// tells the action at work when several were sent at once: the earliest without a result
#[test]
fn tells_the_action_at_work_when_several_were_sent() {
    let mut sent = finished(1, "mcp__playwright__browser_click", "chef");
    sent.extend([act(2, "mcp__playwright__browser_wait_for", "chef"), act(3, "mcp__playwright__browser_click", "chef"), act(4, "mcp__playwright__browser_type", "chef")]);
    assert_eq!(browser_tool(&sent, None), Some("mcp__playwright__browser_wait_for"));
    let done = [finished(1, "mcp__playwright__browser_click", "chef"), finished(2, "mcp__playwright__browser_type", "chef")].concat();
    assert_eq!(browser_tool(&done, None), Some("mcp__playwright__browser_type"));
}

/// are found by the lane of each sub-agent at work
#[test]
fn are_found_by_the_lane_of_each_sub_agent() {
    let agent = |name: &str| SubagentInfo { r#type: name.into(), ..SubagentInfo::default() };
    assert_eq!(testers_at_work(&[agent("browser-tester-2"), agent("Explore"), agent("browser-tester-1"), agent("browser-tester-x")]), [2, 1]);
}

const BOTH: [u64; 2] = [SHARED_LANE, CHROME_LANE];

/// offers its own, its testers’ running, then the browsers of the user’s accounts, always
#[test]
fn offers_its_own_then_testers_then_accounts() {
    assert_eq!(browser_lanes(&[2, 0], &BOTH), [0, 2, SHARED_LANE, CHROME_LANE]);
    assert_eq!(browser_lanes(&[SHARED_LANE, 1], &BOTH), [0, 1, SHARED_LANE, CHROME_LANE]);
    assert_eq!(browser_lanes(&[2, 0], &[]), [0, 2]);
    assert_eq!(browser_lanes(&[SHARED_LANE, 0], &[]), [0], "the shared browser left running is not offered to a folder not trusted");
}

/// shows a browser of the accounts when picked even before it runs, a tester’s only while it runs
#[test]
fn shows_an_accounts_browser_before_it_runs() {
    assert_eq!(shown_lane(SHARED_LANE, &[0], &BOTH), SHARED_LANE);
    assert_eq!(shown_lane(CHROME_LANE, &[0], &BOTH), CHROME_LANE);
    assert_eq!(shown_lane(SHARED_LANE, &[0, SHARED_LANE], &[]), 0);
    assert_eq!(shown_lane(3, &[0], &BOTH), 0);
    assert_eq!(shown_lane(3, &[0, 3], &BOTH), 3);
    assert_eq!(shown_lane(0, &[2], &BOTH), 2);
}

/// offers both browsers of the accounts to a trusted folder, and marks the one the session uses
#[test]
fn offers_both_accounts_browsers_to_a_trusted_folder() {
    assert_eq!(accounts_lanes(false, true), BOTH);
    assert_eq!(accounts_lanes(false, false), [CHROME_LANE], "no shared browser without a Chrome to run it");
    assert!(accounts_lanes(true, true).is_empty());
    assert_eq!(used_accounts_lane(&AccountsBrowser::Chrome), CHROME_LANE);
    assert_eq!(used_accounts_lane(&AccountsBrowser::Shared), SHARED_LANE);
    assert_eq!(accounts_browser_of_lane(CHROME_LANE), Some(AccountsBrowser::Chrome));
    assert_eq!(accounts_browser_of_lane(0), None);
}

/// starts the session’s own browser and the shared one when looked at, never a tester’s
#[test]
fn starts_the_own_and_the_shared_browser_when_looked_at() {
    assert!(launched_by_looking(0));
    assert!(launched_by_looking(SHARED_LANE));
    assert!(!launched_by_looking(2));
}

/// floats over the office for a tester only, not for the session’s own nor the shared one
#[test]
fn floats_over_the_office_for_a_tester_only() {
    assert!(floats_out_of_sight(2));
    assert!(!floats_out_of_sight(0));
    assert!(!floats_out_of_sight(SHARED_LANE));
}

/// keeps the point under the fingers where it is
#[test]
fn keeps_the_point_under_the_fingers() {
    assert_eq!(zoom_at(Zoom::NONE, 2.0, at(100.0, 100.0), VIEW, at(0.0, 0.0)), Zoom { scale: 2.0, x: -100.0, y: -100.0 });
}

/// never lets the page leave a band in the view
#[test]
fn never_lets_the_page_leave_a_band() {
    assert_eq!(zoom_at(Zoom::NONE, 2.0, at(0.0, 0.0), VIEW, at(50.0, 50.0)), Zoom { scale: 2.0, x: 0.0, y: 0.0 });
    assert_eq!(zoom_at(Zoom::NONE, 2.0, at(400.0, 300.0), VIEW, at(-50.0, -50.0)), Zoom { scale: 2.0, x: -400.0, y: -300.0 });
}

/// comes back to no zoom below 1 and stops at 5
#[test]
fn comes_back_to_no_zoom_and_stops_at_five() {
    let zoomed = Zoom { scale: 2.0, x: -100.0, y: -100.0 };
    assert_eq!(zoom_at(zoomed, 0.5, at(0.0, 0.0), VIEW, at(0.0, 0.0)), Zoom::NONE);
    assert_eq!(zoom_at(Zoom::NONE, 9.0, at(0.0, 0.0), VIEW, at(0.0, 0.0)).scale, 5.0);
}

/// turns a finger move into page pixels
#[test]
fn turns_a_finger_move_into_page_pixels() {
    assert_eq!(page_pixels(Size { width: 960.0, height: 540.0 }, Size { width: 1920.0, height: 1080.0 }), 2.0);
}

fn page(url: &str) -> Value {
    json!({ "tabs": [{ "id": "t", "url": url, "title": "" }], "active": "t" })
}

fn browser(state: &mut State, session: &str, lane: u64, shown: Value) -> Vec<Change> {
    let effects = hear(state, json!({ "t": "browser", "sessionId": session, "lane": lane, "browser": shown }));
    effects.changes.iter().filter_map(|change| if let crate::state::Change::Workspace(change) = change { Some(change.clone()) } else { None }).collect()
}

fn lanes(state: &State, session: &str) -> Vec<u64> {
    state.workspace.browsers.lanes_of(session)
}

#[test]
fn the_running_browsers_are_kept_by_session_and_lane() {
    let mut state = connected();
    browser(&mut state, "here", 2, page("about:blank"));
    browser(&mut state, "here", 0, page("about:blank"));
    assert_eq!(lanes(&state, "here"), [0, 2]);
    assert_eq!(state.workspace.browsers.get("here", 2).map(|browser| browser.format.clone()), Some(BrowserFormat::default()));
    browser(&mut state, "here", 2, Value::Null);
    assert_eq!(lanes(&state, "here"), [0]);
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "here" }));
    assert!(lanes(&state, "here").is_empty());
}

#[test]
fn a_tester_that_goes_to_a_page_is_told_to_be_floated() {
    let mut state = connected();
    let arrived = |changes: Vec<Change>| changes.iter().any(|change| matches!(change, Change::Browser { arrived: true, .. }));
    assert!(!arrived(browser(&mut state, "here", 1, page("about:blank"))));
    assert!(arrived(browser(&mut state, "here", 1, page("https://example.com/"))));
    assert!(!arrived(browser(&mut state, "here", 1, page("https://example.com/"))), "the same page again");
    assert!(!arrived(browser(&mut state, "here", 0, page("https://example.com/"))), "the session's own only lights its globe");
}

#[test]
fn a_connection_made_again_keeps_the_browsers_of_a_machine_that_has_not_spoken() {
    let mut state = with_machine();
    browser(&mut state, THERE, 0, page("about:blank"));
    browser(&mut state, "here", 0, page("about:blank"));
    state.lost();
    hear(
        &mut state,
        json!({ "t": "hello", "sessions": [], "browsers": { "here.1": page("about:blank") }, "machines": [{ "id": MACHINE, "name": "Studio", "state": "connecting" }] }),
    );
    assert_eq!((lanes(&state, "here"), lanes(&state, THERE)), (vec![1], vec![0]));
    hear(&mut state, json!({ "t": "machine", "id": MACHINE, "sessions": [], "hello": { "browsers": { "abcd1234_s1.2": page("about:blank") } } }));
    assert_eq!(lanes(&state, THERE), [2]);
    machines(&mut state, "revoked");
    assert!(lanes(&state, THERE).is_empty());
}
