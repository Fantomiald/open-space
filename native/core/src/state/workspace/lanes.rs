//! The browsers of a session: the ones running (`browsers` of src/state/sessions.ts), which lane is shown, and where the
//! pointer is on the page seen (`src/state/browser.ts`, shared/browser.ts). The picture itself and what the user does
//! over it are in [`super::picture`].

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::{AccountsBrowser, BrowserState, Event, Logged, Message, PageElement, SubagentInfo};
use crate::rules::machines::machine_of;
use crate::rules::simulator::SIMULATOR_LANE;
use crate::state::Effects;
use crate::state::layout::pip::went_to_page;
use crate::state::layout::{Point, Size};
use crate::state::store::{MAIN, Store};

/// The lane of a session's view of the shared browser: the one signed in to the user's own accounts. Lane 0 is the
/// session's own browser, lane n the one of its nth tester.
pub const SHARED_LANE: u64 = 99;
/// The lane of the user's own Chrome: no browser of Snowkite's, what the agent last saw there.
pub const CHROME_LANE: u64 = 98;
const MAX_ZOOM: f64 = 5.0;

/// The view zoomed into the page: scaled from its top left corner, then moved by x and y (pixels of the view).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

impl Zoom {
    pub const NONE: Zoom = Zoom { scale: 1.0, x: 0.0, y: 0.0 };
}

/// `zoom` brought to `scale` around `at` (a point of the view), then moved by `pan`: the page always covers the view.
pub fn zoom_at(zoom: Zoom, scale: f64, at: Point, view: Size, pan: Point) -> Zoom {
    let next = scale.clamp(1.0, MAX_ZOOM);
    if next <= 1.01 {
        return Zoom::NONE;
    }
    let held = |value: f64, size: f64| value.max(size - size * next).min(0.0);
    Zoom { scale: next, x: held(at.x - (at.x - zoom.x) * next / zoom.scale + pan.x, view.width), y: held(at.y - (at.y - zoom.y) * next / zoom.scale + pan.y, view.height) }
}

/// The modifier keys held, as CDP counts them.
pub fn modifiers_of(alt: bool, ctrl: bool, meta: bool, shift: bool) -> u8 {
    u8::from(alt) | u8::from(ctrl) << 1 | u8::from(meta) << 2 | u8::from(shift) << 3
}

/// The lanes of the browsers of the user's accounts a session's view offers: the shared browser when Snowkite can run
/// one, and their own Chrome; none for a folder not trusted, which reaches neither.
pub fn accounts_lanes(untrusted: bool, available: bool) -> Vec<u64> {
    match (untrusted, available) {
        (true, _) => vec![],
        (false, true) => vec![SHARED_LANE, CHROME_LANE],
        (false, false) => vec![CHROME_LANE],
    }
}

/// The lane of the browser of the user's accounts a session uses (its own choice, else the setting's).
pub fn used_accounts_lane(used: &AccountsBrowser) -> u64 {
    if *used == AccountsBrowser::Chrome { CHROME_LANE } else { SHARED_LANE }
}

/// The browser of the user's accounts a lane stands for, or none for another lane.
pub fn accounts_browser_of_lane(lane: u64) -> Option<AccountsBrowser> {
    match lane {
        CHROME_LANE => Some(AccountsBrowser::Chrome),
        SHARED_LANE => Some(AccountsBrowser::Shared),
        _ => None,
    }
}

/// The lanes of a session's browsers to pick from: its own, its testers' running, then the browsers of the user's
/// accounts (always offered with it).
pub fn browser_lanes(running: &[u64], accounts: &[u64]) -> Vec<u64> {
    let mut testers: Vec<u64> = running.iter().copied().filter(|lane| *lane != 0 && accounts_browser_of_lane(*lane).is_none()).collect();
    testers.sort_unstable();
    [&[0], testers.as_slice(), accounts].concat()
}

/// The lane shown: the one picked while it runs (an accounts' one even before: looking at it starts it), else the
/// session's own, else the first running.
pub fn shown_lane(chosen: u64, running: &[u64], accounts: &[u64]) -> u64 {
    if accounts.contains(&chosen) || (running.contains(&chosen) && accounts_browser_of_lane(chosen).is_none()) {
        return chosen;
    }
    match running.first() {
        Some(first) if !running.contains(&0) => *first,
        _ => 0,
    }
}

/// Whether looking at a browser starts it: the session's own and the shared one, never a tester's (only its tester does).
pub fn launched_by_looking(lane: u64) -> bool {
    lane == 0 || lane == SHARED_LANE
}

/// Whether a browser taken to a page out of sight floats over the window: a tester's, not those the session's own agent
/// drives.
pub fn floats_out_of_sight(lane: u64) -> bool {
    !launched_by_looking(lane)
}

/// A tool of the session's Playwright server (any name the user gave it): the agent is using its browser.
pub fn is_browser_tool(tool: &str) -> bool {
    tool.strip_prefix("mcp__").is_some_and(|rest| !rest.starts_with('_') && rest.get(1..).is_some_and(|rest| rest.contains("__browser_")))
}

/// What a Playwright tool does, as its name says after `browser_` (click, type, navigate…).
pub fn browser_action_of(tool: &str) -> &str {
    tool.rsplit_once("__browser_").map_or("", |(_, action)| action)
}

/// The Playwright tool the agent (`agent`: a sub-agent's id, none for the session's own) is at in the turn under way.
/// Not only while a call runs: they last a moment, and the agent thinks between them.
pub fn browser_tool<'a>(events: &'a [Logged], agent: Option<&str>) -> Option<&'a str> {
    // an agent often sends several browser actions at once, which run one after the other: the one at work is the
    // earliest of them without a result, not the last one sent
    let mut done = Vec::new();
    let mut current = None;
    for logged in events.iter().rev() {
        match &logged.ev {
            Event::End { .. } => break,
            Event::ActDone { id, .. } => done.push(id),
            Event::Act { who, id, tool, .. } if (who != MAIN).then_some(who.as_str()) == agent => {
                if !is_browser_tool(tool) {
                    break;
                }
                if !done.contains(&id) || current.is_none() {
                    current = Some(tool.as_str());
                }
            }
            _ => {}
        }
    }
    current
}

/// The turn under way is at work in the browser: its agent's last tool is one of Playwright's.
pub fn drives_browser(events: &[Logged]) -> bool {
    browser_tool(events, None).is_some()
}

/// The lanes of the session's testers at work: the sub-agents of type browser-tester-<lane>.
pub fn testers_at_work(subagents: &[SubagentInfo]) -> Vec<u64> {
    subagents.iter().filter_map(|agent| agent.r#type.strip_prefix("browser-tester-")?.parse().ok()).collect()
}

/// A browser's name: its session, and its lane unless it is the session's own (`browserId`).
fn browser_id(session: &str, lane: u64) -> String {
    if lane == 0 { session.to_owned() } else { format!("{session}.{lane}") }
}

fn session_of(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

/// The browsers that are running: the sessions' own and their testers'.
#[derive(Debug, Default)]
pub struct Browsers {
    running: BTreeMap<String, BrowserState>,
    pointed: Option<Pointed>,
}

/// What the server says is at the point of a page the user showed.
#[derive(Debug, Clone, PartialEq)]
pub struct Pointed {
    pub session: String,
    pub lane: u64,
    pub pick: bool,
    pub element: Option<PageElement>,
}

impl Browsers {
    pub fn get(&self, session: &str, lane: u64) -> Option<&BrowserState> {
        self.running.get(&browser_id(session, lane))
    }

    pub fn take_pointed(&mut self, in_simulator: bool) -> Option<Pointed> {
        self.pointed.take_if(|told| (told.lane == SIMULATOR_LANE) == in_simulator)
    }

    /// The lanes of a session's running browsers, its own first.
    pub fn lanes_of(&self, session: &str) -> Vec<u64> {
        let mut lanes: Vec<u64> =
            self.running.keys().filter(|id| session_of(id) == session).map(|id| id.split_once('.').and_then(|(_, lane)| lane.parse().ok()).unwrap_or(0)).collect();
        lanes.sort_unstable();
        lanes
    }

    pub(super) fn hear(&mut self, message: &Message, store: &Store, effects: &mut Effects) {
        match message {
            Message::PointedElement { session_id, lane, pick, element } => {
                self.pointed = Some(Pointed { session: session_id.clone(), lane: *lane, pick: *pick, element: element.clone() });
                effects.changed(Change::Pointed);
            }
            Message::Browser { session_id, lane, browser } => {
                let id = browser_id(session_id, *lane);
                let arrived = floats_out_of_sight(*lane) && went_to_page(self.running.get(&id), browser.as_ref());
                match browser {
                    Some(browser) => self.running.insert(id, browser.clone()),
                    None => self.running.remove(&id),
                };
                effects.changed(Change::Browser { session: session_id.clone(), lane: *lane, arrived });
            }
            // a machine has not spoken to this connection yet: its browsers stay until it says them
            Message::Hello { browsers, .. } => self.replace(|id| machine_of(id).and_then(|machine| store.machine(machine)).is_none(), browsers, effects),
            Message::Machine { id, hello, .. } => self.replace(|key| machine_of(key) == Some(id), &hello.browsers, effects),
            Message::Machines { .. } => {
                let gone = |id: &str| machine_of(id).is_some_and(|machine| store.machine(machine).is_none_or(|machine| machine.shut()));
                self.replace(gone, &BTreeMap::new(), effects);
            }
            Message::Forgotten { session_id } => self.replace(|id| session_of(id) == session_id, &BTreeMap::new(), effects),
            _ => {}
        }
    }

    /// Those `gone` names give way to the ones `told`.
    fn replace(&mut self, gone: impl Fn(&str) -> bool, told: &BTreeMap<String, BrowserState>, effects: &mut Effects) {
        let mut changed = Vec::new();
        self.running.retain(|id, _| {
            let gone = gone(id);
            if gone {
                changed.push(id.clone());
            }
            !gone
        });
        changed.extend(told.keys().cloned());
        self.running.extend(told.clone());
        for id in changed {
            let lane = id.split_once('.').and_then(|(_, lane)| lane.parse().ok()).unwrap_or(0);
            effects.changed(Change::Browser { session: session_of(&id).to_owned(), lane, arrived: false });
        }
    }
}

#[cfg(test)]
mod tests;
