//! The rules of the old `browser.test.ts` that need no browser.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{Value, json};
use shared::accounts::browser::{SHARED_LANE, address_of, browser_id, modifiers, session_of_browser, shown_format};
use shared::types::{AccountsBrowser, BrowserFormat, BrowserState, BrowserTab, KeyEvent, Num, PageSize, Secret};

use super::page::{Zoom, zoom_key};
use super::*;
use crate::base::json::{Json, as_json};
use crate::base::secrets::browser_key;
use crate::claude::process::{LaunchOptions, build_claude_args};
use crate::i18n::PromptTester;

const ENDPOINT: &str = "http://127.0.0.1:4848/browser/s1/cdp/key";

fn object(value: Value) -> Json {
    as_json(&value).clone()
}

fn read(config: &str) -> Value {
    serde_json::from_str(config).unwrap()
}

fn server_of(config: &str) -> (String, Value) {
    let servers = object(read(config)["mcpServers"].clone());
    let (name, server) = servers.into_iter().next().unwrap();
    (name, server)
}

fn words(prompt: &'static str) -> PromptTester {
    PromptTester { description: "d", prompt, shared: "" }
}

/// takes the user’s own, under its name, pointed at the session’s browser
#[test]
fn takes_the_users_own_server() {
    let user = object(json!({
        "web": { "type": "stdio", "command": "/usr/bin/npx", "args": ["@playwright/mcp@latest", "--browser", "firefox", "--headless", "--user-data-dir=/tmp/p", "--caps", "vision"], "env": { "PATH": "/bin" } },
        "other": { "command": "x" },
    }));
    let (name, server) = server_of(&browser_mcp_config(ENDPOINT, &user, None, None, None));
    assert_eq!(name, "web");
    assert_eq!(server["command"], "/usr/bin/npx");
    assert_eq!(server["env"], json!({ "PATH": "/bin" }));
    assert_eq!(server["args"], json!(["@playwright/mcp@latest", "--caps", "vision", "--cdp-endpoint", ENDPOINT]));
}

/// is npx @playwright/mcp when the user has none
#[test]
fn is_npx_when_the_user_has_none() {
    let (name, server) = server_of(&browser_mcp_config(ENDPOINT, &object(json!({ "other": { "command": "x" } })), None, None, None));
    assert_eq!(name, "playwright");
    let mut args = vec!["-y", "@playwright/mcp@0.0.88", "--cdp-endpoint", ENDPOINT];
    if cfg!(windows) {
        args.splice(0..0, ["/d", "/c", "npx"]);
    }
    assert_eq!(server["command"], if cfg!(windows) { "cmd.exe" } else { "npx" });
    assert_eq!(server["args"], json!(args));
}

/// runs through the filter that hides the session’s keys, when given one
#[test]
fn runs_through_the_filter() {
    let user = object(json!({ "web": { "command": "/usr/bin/npx", "args": ["@playwright/mcp@latest"], "env": { "PATH": "/bin" } } }));
    let (_, server) = server_of(&browser_mcp_config(ENDPOINT, &user, None, Some("/app/snowkite-server"), None));
    assert_eq!(server["command"], "/app/snowkite-server");
    assert_eq!(server["args"], json!(["playwright-filter", "/usr/bin/npx", "@playwright/mcp@latest", "--cdp-endpoint", ENDPOINT]));
    assert_eq!(server["env"], json!({ "PATH": "/bin" }));
    let shared = read(&browser_mcp_config(ENDPOINT, &Json::new(), Some("http://h/shared"), Some("/f"), None));
    assert!(as_json(&shared["mcpServers"]).values().all(|each| each["command"] == "/f" && each["args"][0] == "playwright-filter"));
    let tester = read(&tester_agents(ENDPOINT, &Json::new(), &words("p"), Some("http://h/shared"), false, Some("/f"), None))[tester_agent(1)].clone();
    assert!(tester["mcpServers"].as_array().unwrap().iter().all(|each| as_json(each).values().next().unwrap()["command"] == "/f"));
}

/// The value after `flag` on claude's command line.
fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == flag).map(|at| args[at + 1].as_str())
}

fn launched() -> LaunchOptions {
    LaunchOptions { session_id: "s1".to_owned(), name: "Ada".to_owned(), ..LaunchOptions::default() }
}

/// reaches claude with --mcp-config, and the session is told its browser is shown
#[test]
fn reaches_claude_with_its_config() {
    let config = browser_mcp_config(ENDPOINT, &Json::new(), None, None, None);
    let args = build_claude_args(&LaunchOptions { mcp_config: Some(config.clone()), ..launched() });
    assert_eq!(after(&args, "--mcp-config"), Some(config.as_str()));
    assert!(after(&args, "--append-system-prompt").unwrap().contains("Playwright"));
    let without = build_claude_args(&launched()).join(" ");
    assert!(!without.contains("--mcp-config") && !without.contains("Playwright"), "{without}");
}

/// gives each tester a server of its own on a browser of its own, and keeps the session’s from them
#[test]
fn gives_each_tester_a_browser_of_its_own() {
    let user = object(json!({ "web": { "command": "npx", "args": ["@playwright/mcp@latest"] } }));
    let agents = read(&tester_agents(ENDPOINT, &user, &words("use tester-browser"), None, false, None, None));
    assert_eq!(as_json(&agents).len(), TESTERS as usize);
    let second = &agents[tester_agent(2)];
    assert_eq!(second["mcpServers"], json!([{ "tester-browser-2": { "command": "npx", "args": ["@playwright/mcp@latest", "--cdp-endpoint", format!("{ENDPOINT}/lane/2")] } }]));
    assert_eq!(second["prompt"], "use tester-browser-2");
    assert_eq!(second["disallowedTools"], json!(["mcp__web"]));
    let args = build_claude_args(&LaunchOptions { resume: true, agents: Some(agents.to_string()), ..launched() });
    assert!(read(after(&args, "--agents").unwrap())[tester_agent(4)].is_object());
}

/// adds the shared browser, under a name of its own
#[test]
fn adds_the_shared_browser() {
    let shared = "http://127.0.0.1:4848/browser/s1/shared/key";
    let user = object(json!({ "web": { "command": "npx", "args": ["@playwright/mcp@latest", "--extension"] } }));
    let servers = read(&browser_mcp_config(ENDPOINT, &user, Some(shared), None, None))["mcpServers"].clone();
    assert_eq!(as_json(&servers).keys().collect::<Vec<_>>(), ["web", "shared-browser"]);
    assert_eq!(servers["shared-browser"]["args"], json!(["@playwright/mcp@latest", "--cdp-endpoint", shared]));
}

/// gives each tester the shared browser on its own lane
#[test]
fn gives_each_tester_the_shared_browser() {
    let shared = "http://127.0.0.1:4848/browser/s1/shared/key";
    let user = object(json!({ "web": { "command": "npx", "args": ["@playwright/mcp@latest"] } }));
    let agents = read(&tester_agents(ENDPOINT, &user, &words("use tester-browser and shared-browser"), Some(shared), false, None, None));
    let second = &agents[tester_agent(2)];
    assert_eq!(second["mcpServers"][1], json!({ "tester-shared-2": { "command": "npx", "args": ["@playwright/mcp@latest", "--cdp-endpoint", format!("{shared}/lane/2")] } }));
    assert_eq!(second["prompt"], "use tester-browser-2 and tester-shared-2");
    assert_eq!(second["disallowedTools"], json!(["mcp__web", "mcp__shared-browser"]));
}

/// leaves the shared browser out when not asked
#[test]
fn leaves_the_shared_browser_out() {
    let servers = read(&browser_mcp_config(ENDPOINT, &Json::new(), None, None, None))["mcpServers"].clone();
    assert_eq!(as_json(&servers).keys().collect::<Vec<_>>(), ["playwright"]);
    let tester = read(&tester_agents(ENDPOINT, &Json::new(), &words("p"), None, false, None, None))[tester_agent(1)].clone();
    assert_eq!(tester["mcpServers"].as_array().unwrap().len(), 1);
    assert_eq!(tester["disallowedTools"], json!(["mcp__playwright"]));
}

/// keeps the user’s own Chrome from every tester when the session has it
#[test]
fn keeps_the_users_chrome_from_testers() {
    let agents = read(&tester_agents(ENDPOINT, &Json::new(), &words("p"), None, true, None, None));
    for lane in 1..=TESTERS {
        assert_eq!(agents[tester_agent(lane)]["disallowedTools"], json!(["mcp__playwright", "mcp__claude-in-chrome"]));
    }
}

/// names each browser of a session by its lane
#[test]
fn names_each_browser_by_its_lane() {
    assert_eq!(browser_id("s1", 0), "s1");
    assert_eq!(browser_id("s1", 2), "s1.2");
    assert_eq!(session_of_browser("s1.2"), "s1");
}

/// gets a key of its own session, which another session’s does not open
#[test]
fn gets_a_key_of_its_own_session() {
    let key = |secret: &str, session: &str| browser_key(&Secret::from(secret.to_owned()), session).expose().to_owned();
    assert_eq!(key("secret", "s1"), key("secret", "s1"));
    assert_ne!(key("secret", "s1"), key("secret", "s2"));
    assert_ne!(key("secret", "s1"), key("other", "s1"));
    // createHmac('sha256', 'secret').update('browser:s1').digest('hex').slice(0, 32)
    assert_eq!(key("secret", "s1"), "4513263a309bb7e70c460b0871995a42");
}

#[test]
fn reads_the_users_servers_again_when_the_file_changes() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join(".claude.json");
    let servers = user_mcp_servers(file.clone());
    assert!(servers().is_empty());
    std::fs::write(&file, r#"{"mcpServers":{"a":{"command":"x"}}}"#).unwrap();
    assert_eq!(servers().keys().collect::<Vec<_>>(), ["a"]);
    std::fs::write(&file, "not json").unwrap();
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    assert!(servers().is_empty());
}

#[test]
fn tells_whether_a_session_has_the_shared_browser() {
    assert!(has_shared_browser(Some(&browser_mcp_config(ENDPOINT, &Json::new(), Some("http://h/s"), None, None))));
    assert!(!has_shared_browser(Some(&browser_mcp_config(ENDPOINT, &Json::new(), None, None, None))));
    assert!(!has_shared_browser(Some("{")));
    assert!(!has_shared_browser(None));
}

/// is the one chosen in the settings, for a trusted folder only
#[test]
fn is_the_one_chosen_for_a_trusted_folder() {
    assert_eq!(accounts_browser_of(AccountsBrowser::Shared, false), Some(AccountsBrowser::Shared));
    assert_eq!(accounts_browser_of(AccountsBrowser::Chrome, false), Some(AccountsBrowser::Chrome));
    assert_eq!(accounts_browser_of(AccountsBrowser::Chrome, true), None, "a folder not trusted never reaches the user’s Chrome");
    assert_eq!(accounts_browser_of(AccountsBrowser::Shared, true), None, "nor the shared browser");
}

/// opens the user's Chrome in the background on macOS, only when it is closed
#[tokio::test]
async fn opens_the_users_chrome_only_when_closed() {
    async fn calls(running: bool, mac: bool) -> Vec<String> {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        open_user_chrome(mac, move |command, args| {
            log.borrow_mut().push([&[command], args].concat().join(" "));
            std::future::ready(command != "pgrep" || running)
        })
        .await;
        seen.take()
    }
    assert_eq!(calls(false, true).await, ["pgrep -x Google Chrome", "open -g -a Google Chrome"]);
    assert_eq!(calls(true, true).await, ["pgrep -x Google Chrome"]);
    assert!(calls(false, false).await.is_empty());
}

/// takes its browser with it when it is a tester, not otherwise
#[test]
fn takes_a_testers_browser_with_it() {
    assert_eq!(tester_lane(&tester_agent(3)), 3);
    assert_eq!(tester_lane("general-purpose"), 0);
    assert_eq!(tester_lane("browser-tester-x"), 0);
    assert_eq!(tester_lane("browser-tester-+1"), 0);
}

/// opens local addresses in http, hosts in https, and searches the rest
#[test]
fn opens_what_the_address_bar_was_given() {
    for (typed, opened) in [
        ("localhost:5173/login", "http://localhost:5173/login"),
        ("127.0.0.1:4848", "http://127.0.0.1:4848"),
        ("example.com", "https://example.com"),
        ("https://example.com/a b", "https://example.com/a b"),
        ("how to center a div", "https://www.google.com/search?q=how%20to%20center%20a%20div"),
        ("about:blank", "about:blank"),
    ] {
        assert_eq!(address_of(typed).as_deref(), Some(opened), "{typed}");
    }
}

/// refuses other schemes
#[test]
fn refuses_other_schemes() {
    for typed in ["javascript:alert(1)", "file:///etc/passwd", "chrome://settings", "  "] {
        assert_eq!(address_of(typed), None, "{typed}");
    }
}

fn state(size: Option<(f64, f64)>) -> BrowserState {
    BrowserState {
        tabs: Vec::new(),
        active: None,
        format: BrowserFormat::Desktop,
        size: size.map(|(width, height)| PageSize { width: Num(width), height: Num(height) }),
        pointer: None,
        typing: false,
        password: None,
        typing_checks: None,
    }
}

/// is the one picked until a page is pictured
#[test]
fn is_the_format_picked_until_a_picture() {
    assert_eq!(shown_format(&state(None)), BrowserFormat::Desktop);
}

/// follows the size the agent gave the page
#[test]
fn follows_the_size_of_the_page() {
    assert_eq!(shown_format(&state(Some((375.0, 667.0)))), BrowserFormat::Mobile);
    assert_eq!(shown_format(&state(Some((768.0, 1024.0)))), BrowserFormat::Desktop);
}

/// types characters, and Enter as a carriage return
#[test]
fn types_characters_and_enter() {
    assert_eq!(
        key_event(&KeyEvent::Down, "a", "KeyA", 0),
        json!({ "type": "keyDown", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": 0, "text": "a", "unmodifiedText": "a" })
    );
    assert_eq!(key_event(&KeyEvent::Down, "Enter", "Enter", 0)["text"], "\r");
    assert_eq!(key_event(&KeyEvent::Up, "a", "KeyA", 0)["type"], "keyUp");
}

/// sends the keys that type nothing with their code, and ⌘A as select all
#[test]
fn sends_the_keys_that_type_nothing() {
    assert_eq!(
        key_event(&KeyEvent::Down, "ArrowLeft", "ArrowLeft", 0),
        json!({ "type": "rawKeyDown", "key": "ArrowLeft", "code": "ArrowLeft", "windowsVirtualKeyCode": 37, "modifiers": 0 })
    );
    let select_all = key_event(&KeyEvent::Down, "a", "KeyA", modifiers::META);
    assert_eq!(select_all["type"], "rawKeyDown");
    assert_eq!(select_all["commands"], json!(["selectAll"]));
}

/// types punctuation rather than the key sharing its character code (. is 46, Delete)
#[test]
fn types_punctuation() {
    for key in [".", "'", "(", "&", "%", "$", "#", "!", "\""] {
        let down = key_event(&KeyEvent::Down, key, "", 0);
        assert_eq!(down["text"], key);
        assert!(![33, 34, 35, 36, 37, 38, 39, 40, 46].contains(&down["windowsVirtualKeyCode"].as_i64().unwrap()), "{key} sent as another key");
    }
    assert_eq!(key_event(&KeyEvent::Down, "7", "Digit7", 0)["windowsVirtualKeyCode"], 55);
}

/// follows each picture with the next part's headers, which is when Chrome shows it
#[test]
fn follows_each_picture_with_the_next_headers() {
    let jpeg = [0xff, 0xd8, 0xff, 0xd9];
    let part = picture_part(&jpeg);
    assert_eq!(part[..jpeg.len()], jpeg);
    assert_eq!(part[jpeg.len()..], *format!("\r\n{PICTURE_HEAD}").as_bytes());
    assert_eq!(PICTURE_HEAD, format!("--{BOUNDARY}\r\nContent-Type: image/jpeg\r\n\r\n"));
}

// not carried: keeps clicks inside the picture and known actions only
// because: what a page sends is checked by web/messages, carried with server/src/web/messages/

/// keeps the shared browser’s
#[tokio::test]
async fn keeps_the_shared_browsers_profile() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["_shared", "gone", "s1"] {
        std::fs::create_dir(folder.path().join(name)).unwrap();
    }
    std::fs::write(folder.path().join("gone/Cookies"), "made up").unwrap();
    std::fs::write(folder.path().join("stray"), "").unwrap();
    idle_browsers(folder.path().to_owned()).sweep_profiles(&HashSet::from(["s1".to_owned()])).await;
    assert_eq!(["_shared", "gone", "s1", "stray"].map(|name| folder.path().join(name).exists()), [true, false, true, false]);
}

fn idle_browsers(folder: PathBuf) -> Rc<Browsers> {
    Browsers::new(Options { chrome: None, folder, on_state: Box::new(|_, _| {}), log: Box::new(|_, _| {}) })
}

/// never plays sound out loud
#[test]
fn never_plays_sound() {
    for shared in [true, false] {
        assert!(chrome_args(Path::new("/p/s1"), shared, None).contains(&"--mute-audio".to_owned()));
    }
}

/// keeps every window of the shared browser drawn: each owner works in a window of its own, side by side
#[test]
fn keeps_every_shared_window_drawn() {
    let kept = "--disable-backgrounding-occluded-windows".to_owned();
    assert!(chrome_args(Path::new("/p/_shared"), true, None).contains(&kept));
    let own = chrome_args(Path::new("/p/s1"), false, None);
    assert!(!own.contains(&kept));
    assert!(own.contains(&"--user-data-dir=/p/s1".to_owned()));
    assert_eq!(own.last().unwrap(), "about:blank");
}

/// does not look like a robot: no automation flag, a real screen, the user agent of a desktop Chrome
#[test]
fn does_not_look_like_a_robot() {
    let args = chrome_args(Path::new("/p/s1"), false, Some("Mozilla/5.0 Chrome/158.0.0.0"));
    assert!(args.contains(&"--disable-blink-features=AutomationControlled".to_owned()));
    assert!(args.iter().any(|arg| arg.starts_with("--screen-info=")));
    assert!(args.contains(&"--user-agent=Mozilla/5.0 Chrome/158.0.0.0".to_owned()));
    assert!(!chrome_args(Path::new("/p/s1"), false, None).iter().any(|arg| arg.starts_with("--user-agent=")));
    assert_eq!(
        user_agent_of("Google Chrome 158.0.8127.108\n", "macos").as_deref(),
        Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36")
    );
    assert_eq!(user_agent_of("Google Chrome 158.0.8127.108", "windows"), None);
    assert_eq!(user_agent_of("nothing", "macos"), None);
}

#[test]
fn launches_the_chrome_named_else_the_first_installed() {
    let folder = tempfile::tempdir().unwrap();
    let chrome = folder.path().join("chrome");
    std::fs::write(&chrome, "").unwrap();
    let named = |path: &Path| find_chrome(&[("OFFICE_CHROME".to_owned(), path.display().to_string())].into());
    assert_eq!(named(&chrome), Some(chrome.clone()));
    assert_eq!(named(&folder.path().join("missing")), None);
}

/// is never the shared one, nor a tester that does not exist
#[tokio::test]
async fn is_never_the_shared_one() {
    let folder = tempfile::tempdir().unwrap();
    let browsers = idle_browsers(folder.path().to_owned());
    for lane in [SHARED_LANE, TESTERS + 1] {
        assert_eq!(browsers.version("s1", lane).await.unwrap_err(), "no such browser");
        assert_eq!(browsers.socket("s1", lane).await.unwrap_err(), "no such browser");
    }
}

/// The check run in the page, on a document of our own: the page's script, run by the computer's Node.
fn focused(document: &str) -> Value {
    let script = format!("const document = {document}; console.log(JSON.stringify({FOCUSED_FIELD}))");
    let ran = std::process::Command::new("node").args(["-e", &script]).output().expect("Node runs the page's script");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    serde_json::from_slice(&ran.stdout).unwrap()
}

/// is a password field, else another field to write in
#[test]
fn is_a_password_field_else_another() {
    let input = |kind: &str| format!("{{ activeElement: {{ tagName: 'INPUT', type: '{kind}' }} }}");
    assert_eq!(focused(&input("password")), "password");
    assert_eq!(focused(&input("text")), "text");
    assert_eq!(focused("{ activeElement: { tagName: 'TEXTAREA' } }"), "text");
    assert_eq!(focused("{ activeElement: { tagName: 'DIV', isContentEditable: true } }"), "text");
    assert_eq!(focused(&input("submit")), false);
    assert_eq!(focused("{ activeElement: { tagName: 'BODY' } }"), false);
    assert_eq!(focused("{ activeElement: null }"), false);
}

/// is looked for in the frames of the page’s site and in web components, never in another site’s frame
#[test]
fn is_looked_for_in_frames_and_components() {
    let password = "{ tagName: 'INPUT', type: 'password' }";
    assert_eq!(focused(&format!("{{ activeElement: {{ tagName: 'IFRAME', contentDocument: {{ activeElement: {password} }} }} }}")), "password");
    assert_eq!(focused("{ activeElement: { tagName: 'IFRAME', contentDocument: { activeElement: { tagName: 'BODY' } } } }"), false, "no field in the frame");
    assert_eq!(focused("{ activeElement: { tagName: 'IFRAME', contentDocument: null } }"), "frame");
    assert_eq!(focused(&format!("{{ activeElement: {{ tagName: 'LOGIN-FORM', shadowRoot: {{ activeElement: {password} }} }} }}")), "password");
    assert_eq!(focused("{ activeElement: { tagName: 'LOGIN-FORM', shadowRoot: null } }"), false, "a closed shadow root");
}

fn answer(site: &str, challenge: Value, answered: &[&str]) -> AuthAnswer {
    auth_answer(site, &object(challenge), &answered.iter().map(|origin| (*origin).to_owned()).collect())
}

const STAGING: &str = "https://staging.example.org/en";

/// goes to the site’s own host, once per origin
#[test]
fn goes_to_the_sites_own_host() {
    let asked = json!({ "source": "Server", "origin": "https://staging.example.org" });
    assert_eq!(answer(STAGING, asked.clone(), &[]), AuthAnswer::Login);
    // http://site asking, then sending to https://site: Chrome asks again, for another origin of the same site
    assert_eq!(answer("http://staging.example.org", asked.clone(), &["http://staging.example.org"]), AuthAnswer::Login);
    assert_eq!(answer(STAGING, asked, &["https://staging.example.org"]), AuthAnswer::Refused);
}

/// never goes to another host nor to a proxy
#[test]
fn never_goes_to_another_host() {
    for challenge in [
        json!({ "source": "Server", "origin": "https://login.example.net" }),
        json!({ "source": "Server", "origin": "https://staging.example.org.example.net" }),
        json!({ "source": "Proxy", "origin": "https://staging.example.org" }),
        json!({}),
    ] {
        assert_eq!(answer(STAGING, challenge.clone(), &[]), AuthAnswer::Elsewhere, "{challenge}");
    }
}

fn tab(id: &str, url: &str) -> BrowserTab {
    BrowserTab { id: id.to_owned(), url: url.to_owned(), title: String::new() }
}

fn tabs() -> Vec<BrowserTab> {
    vec![tab("a", "https://tagmanager.google.com/#/container/1"), tab("b", "https://staging.example.org/login?next=/")]
}

fn typed(tabs: &[BrowserTab], url: &str) -> Option<String> {
    typing_tab(tabs, url).map(|tab| tab.id.clone())
}

/// is the one on the site of the address given, else the only one
#[test]
fn is_the_tab_on_the_site_given() {
    let tabs = tabs();
    assert_eq!(typed(&tabs, "https://staging.example.org").as_deref(), Some("b"));
    assert_eq!(typed(&tabs, "https://staging.example.org/login").as_deref(), Some("b"));
    assert_eq!(typed(&tabs, "https://staging.example.org/admin"), None);
    assert_eq!(typed(&tabs, "https://other.example.org/"), None);
    // several tabs: never the one the view shows, which may be another site's (a tab a page opened)
    assert_eq!(typed(&tabs, ""), None);
    assert_eq!(typed(&tabs[..1], "").as_deref(), Some("a"));
}

/// is never a site whose address only starts like the one given
#[test]
fn is_never_a_lookalike_site() {
    let mut all =
        VecDeque::from(vec![tab("c", "https://staging.example.org.attacker.net/login"), tab("d", "https://staging.example.org:8443/"), tab("e", "http://staging.example.org/")]);
    assert_eq!(typed(all.make_contiguous(), "https://staging.example.org"), None);
    all.extend(tabs());
    assert_eq!(typed(all.make_contiguous(), "https://staging.example.org").as_deref(), Some("b"));
}

/// is told back without its query nor fragment
#[test]
fn is_told_back_without_its_query() {
    assert_eq!(short_address("https://staging.example.org/login?token=abc#x"), "https://staging.example.org/login");
    assert_eq!(short_address("about:blank#open-space-helper"), "about:blank");
    assert_eq!(short_address("not an address?x"), "not an address");
}

#[test]
fn names_the_zoom_shortcuts() {
    const SHIFT: u32 = 8;
    let (ctrl, meta) = (modifiers::CTRL, modifiers::META);
    for held in [ctrl, meta, meta | SHIFT] {
        assert_eq!(zoom_key("+", "Equal", held), Some(Zoom::In), "{held}");
        assert_eq!(zoom_key("=", "Equal", held), Some(Zoom::In), "{held}");
        assert_eq!(zoom_key("-", "Minus", held), Some(Zoom::Out), "{held}");
        assert_eq!(zoom_key("_", "Minus", held), Some(Zoom::Out), "{held}");
        assert_eq!(zoom_key("0", "Digit0", held), Some(Zoom::Reset), "{held}");
        assert_eq!(zoom_key("", "NumpadAdd", held), Some(Zoom::In), "{held}");
        assert_eq!(zoom_key("", "NumpadSubtract", held), Some(Zoom::Out), "{held}");
        assert_eq!(zoom_key("Insert", "Numpad0", held), Some(Zoom::Reset), "{held}");
        assert_eq!(zoom_key("a", "KeyA", held), None, "{held}");
    }
    // a French keyboard gives another character on the zero's key
    assert_eq!(zoom_key("à", "Digit0", meta), Some(Zoom::Reset));
    assert_eq!(zoom_key(")", "Digit0", meta | SHIFT), None);
    for held in [0, SHIFT, 1, ctrl | 1, meta | 1] {
        assert_eq!(zoom_key("=", "Equal", held), None, "{held}");
        assert_eq!(zoom_key("0", "Numpad0", held), None, "{held}");
    }
}
