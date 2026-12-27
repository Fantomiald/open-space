use std::cell::RefCell;
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::protocol::{AccountApi, ClaudeAccount, ModelChoice, WorkerOptionValue};

use super::read::*;
use super::*;

fn option(id: &str, current: &str, values: &[&str]) -> WorkerOption {
    WorkerOption {
        id: id.into(),
        name: id.into(),
        current: current.into(),
        values: values.iter().map(|value| WorkerOptionValue { id: (*value).into(), name: (*value).into(), description: None }).collect(),
        ..Default::default()
    }
}

#[test]
fn keeps_an_unknown_current_model() {
    let choices = vec![ModelChoice { value: "opus".into(), label: "Opus".into(), ..Default::default() }];
    let kept = retain_unknown(choices, "claude-private-full-name");
    assert_eq!(kept.iter().map(|choice| choice.value.as_str()).collect::<Vec<_>>(), ["opus", "claude-private-full-name"]);
    assert_eq!(retain_unknown(kept, "opus").len(), 2);
}

#[test]
fn short_model_names_drop_only_a_trailing_parenthetical() {
    let choice = |label: &str| ModelChoice { value: "model".into(), label: label.into(), ..Default::default() };
    assert_eq!(short_model_name(&choice("Opus (latest)")), "Opus");
    assert_eq!(short_model_name(&choice("Opus(latest)")), "Opus");
    assert_eq!(short_model_name(&choice("Opus (latest) ")), "Opus (latest) ");
    assert_eq!(short_model_name(&choice("Opus (latest")), "Opus (latest");
}

#[test]
fn what_was_chosen_for_an_agent_counts_only_until_its_session_speaks() {
    let option = option("mode", "standard", &["standard", "fast"]);
    assert_eq!(option_current(&option, Some("fast"), false), "fast");
    assert_eq!(option_current(&option, Some("missing"), false), "standard");
    assert_eq!(option_current(&option, Some("fast"), true), "standard");
}

#[test]
fn only_two_values_one_of_them_off_are_a_switch() {
    assert_eq!(switch_of(&option("speed", "off", &["off", "fast"])), Some(("off".into(), "fast".into())));
    assert_eq!(switch_of(&option("speed", "off", &["off", "on", "fast"])), None);
    assert_eq!(switch_of(&option("speed", "low", &["low", "high"])), None);
}

#[test]
fn accounts_are_default_first_and_found_by_their_address() {
    let mut main = AccountInfo { claude: ClaudeAccount { logged_in: true, ..Default::default() }, ..Default::default() };
    main.claude.email = Some("main@example.test".into());
    let other = AccountInfo { id: "other".into(), name: "Other".into(), api: Some(AccountApi { provider: ApiProvider::Custom, ..Default::default() }), ..Default::default() };
    let accounts = vec![other, main];
    let ordered = ordered_accounts(&accounts, "");
    assert_eq!(ordered.iter().map(|account| account.id.as_str()).collect::<Vec<_>>(), ["", "other"]);
    assert!(account_matches(ordered[0], "MAIN@EXAMPLE"));
    // a conversation cannot go from Claude to another maker's models
    assert!(!account_allowed(&accounts[0], Some(&accounts[1]), true, ""));
    assert!(account_allowed(&accounts[0], Some(&accounts[1]), false, ""));
}

#[test]
fn a_change_is_sent_as_the_page_sends_it() {
    let sent = |tuned: Tuned| tuned.message("s").map(|message| serde_json::to_value(message).unwrap());
    assert_eq!(sent(Tuned::Change(TuneChange { model: Some(String::new()), ..Default::default() })), Some(json!({"t":"tune","sessionId":"s","model":""})));
    assert_eq!(sent(Tuned::Change(TuneChange { effort: Some(Effort::from("")), ..Default::default() })), Some(json!({"t":"tune","sessionId":"s","effort":""})));
    assert_eq!(sent(Tuned::Account("a".into())), Some(json!({"t":"sessionAccount","sessionId":"s","account":"a"})));
    assert_eq!(sent(Tuned::Provider("codex".into())), Some(json!({"t":"switchProvider","sessionId":"s","to":"codex"})));
    assert_eq!(sent(Tuned::Isolated(true)), None);
}

fn body(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    let elsewhere = el().key("elsewhere").size(120.0, 40.0).on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.set_project("/elsewhere")));
    let foot = row().w_full().gap(300.0).padding(20.0).children(session_tune_menu(app, "tune", "a", false, None)).child(elsewhere);
    col().w_full().h_full().child(el().grow(1.0)).child(foot)
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

impl Desk {
    fn sized(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El, size: (f32, f32)) -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        Self { rt, sent }
    }

    /// The panel of a session, open.
    fn open(session: Value, more: Value) -> Self {
        let mut desk = Self::sized(view, (1200.0, 800.0));
        desk.session(session, more);
        desk.click("tune-trigger");
        desk
    }

    fn session(&mut self, extra: Value, more: Value) {
        let mut session = json!({"id":"a","name":"A","state":"wait","resumable":true,"permissionMode":"auto","cwd":"/code/app"});
        let mut hello = json!({"t":"hello"});
        for (from, to) in [(extra, &mut session), (more, &mut hello)] {
            for (key, value) in from.as_object().expect("fields") {
                to[key] = value.clone();
            }
        }
        hello["sessions"] = json!([session]);
        self.hears(hello);
    }

    fn hears(&mut self, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.frame();
    }

    fn frame(&mut self) {
        for _ in 0..3 {
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn click(&mut self, key: &str) {
        assert!(self.shows(key), "no {key}");
        self.rt.click(key);
        self.frame();
    }

    fn hover(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn key(&mut self, key: Key) {
        let event = KeyEvent { key, mods: Mods::default() };
        self.rt.key(event.clone());
        self.rt.update(|app, tx| {
            crate::key(app, &event, tx);
        });
        self.frame();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0
    }

    /// What was asked of the server for the session, in turn.
    fn asked(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a sent message"));
        all.filter(|message| ["tune", "sessionAccount", "switchProvider"].contains(&message["t"].as_str().unwrap_or_default())).collect()
    }
}

fn three_accounts() -> Value {
    json!({"t":"accounts","accounts":[
        {"id":"","name":"","loggedIn":true,"email":"me@example.test"},
        {"id":"other","name":"Other","loggedIn":true},
        {"id":"off","name":"Off","loggedIn":false}
    ]})
}

fn codex(more: Value) -> Value {
    json!({"workerStatus":{"codex":"ready"},"workerDetails":{"codex":more}})
}

#[test]
fn the_panel_opens_above_its_button_with_the_settings_of_claude() {
    let desk = Desk::open(json!({}), json!({}));
    let ([x, y, w, h], [left, top, ..]) = (desk.rect("tune-panel"), desk.rect("tune-trigger"));
    assert!((x - left).abs() < 1.0 && w == WIDTH && (y + h + 8.0 - top).abs() < 1.5, "the panel is at {x} {y} {w} {h}, its button at {left} {top}");
    for key in ["tune-model", "tune-effort-auto", "tune-effort-max", "tune-permissions-auto", "tune-permissions-plan", "tune-fast", "tune-ultracode"] {
        assert!(desk.shows(key), "no {key}");
    }
    for never in ["tune-permissions-bypassPermissions", "tune-permissions-dontAsk", "tune-account", "tune-runs-on", "tune-isolate"] {
        assert!(!desk.shows(never), "{never}");
    }
}

#[test]
fn each_choice_is_sent_alone_and_the_panel_stays_open() {
    let mut desk = Desk::open(json!({"effort":"low"}), json!({}));
    for key in ["tune-effort-high", "tune-effort-auto", "tune-permissions-plan", "tune-fast", "tune-ultracode"] {
        desk.click(key);
    }
    assert_eq!(
        desk.asked(),
        [
            json!({"t":"tune","sessionId":"a","effort":"high"}),
            json!({"t":"tune","sessionId":"a","effort":""}),
            json!({"t":"tune","sessionId":"a","permissionMode":"plan"}),
            json!({"t":"tune","sessionId":"a","fastMode":true}),
            json!({"t":"tune","sessionId":"a","ultracode":true}),
        ]
    );
    assert!(desk.rt.state.menus.is_open());
}

#[test]
fn the_arrows_move_along_the_efforts_and_enter_chooses() {
    let mut desk = Desk::open(json!({"effort":"low"}), json!({}));
    desk.rt.update(|_, tx| tx.focus("tune-effort-low", true));
    desk.frame();
    desk.key(Key::Right);
    assert_eq!(desk.asked(), Vec::<Value>::new(), "going past an effort is not choosing it");
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({"t":"tune","sessionId":"a","effort":"medium"})]);
}

#[test]
fn the_models_open_beside_the_panel_under_the_pointer_and_close_once_chosen() {
    let mut desk =
        Desk::open(json!({}), json!({"models":[{"value":"default","label":"Default (recommended)","efforts":["low"]},{"value":"opus","label":"Opus (latest)","efforts":[]}]}));
    desk.hover("tune-model");
    let ([x, y, ..], [left, _, w, _], [_, top, ..]) = (desk.rect("tune-list"), desk.rect("tune-panel"), desk.rect("tune-model"));
    assert!((x - left - w - 8.0).abs() < 1.5 && (y - top).abs() < 1.5, "the list is at {x} {y}, the panel ends at {} and its row at {top}", left + w);
    // the pointer goes across the gap and the panel: the list waits for it
    desk.rt.pointer_move(x - 4.0, top + 10.0);
    desk.frame();
    assert!(desk.shows("tune-list"));
    desk.click("tune-model-opus");
    assert_eq!(desk.asked(), [json!({"t":"tune","sessionId":"a","model":"opus"})]);
    assert!(!desk.shows("tune-list") && desk.shows("tune-panel"));
    assert_eq!(desk.rt.presented_focus_key(), Some("tune-model"));
    desk.hover("tune-permissions-auto");
    desk.hover("tune-model");
    desk.click("tune-model-default");
    assert_eq!(desk.asked(), [json!({"t":"tune","sessionId":"a","model":""})]);
}

#[test]
fn a_model_that_takes_no_effort_nor_fast_mode_does_not_offer_them() {
    let mut desk = Desk::open(json!({"model":"haiku"}), json!({"models":[{"value":"haiku","label":"Haiku","efforts":[]}]}));
    assert!(!desk.shows("tune-effort-auto") && !desk.shows("tune-fast"));
    desk.session(json!({"model":"haiku","fastMode":true,"fastModeBlocked":"free"}), json!({"models":[{"value":"haiku","label":"Haiku","efforts":[]}]}));
    assert!(desk.shows("tune-fast"), "on, it can be turned off");
}

#[test]
fn from_an_agent_an_account_brings_the_session_back_to_claude_first() {
    let mut desk = Desk::open(json!({"provider":"codex"}), codex(json!({})));
    desk.hears(three_accounts());
    desk.hover("tune-account");
    desk.click("tune-account-other");
    assert_eq!(desk.asked(), [json!({"t":"switchProvider","sessionId":"a","to":"claude"}), json!({"t":"sessionAccount","sessionId":"a","account":"other"})]);
}

#[test]
fn a_signed_out_account_cannot_be_chosen_and_a_search_narrows_the_list() {
    let mut desk = Desk::open(json!({}), codex(json!({})));
    desk.hears(three_accounts());
    desk.hover("tune-account");
    assert_eq!(desk.rt.presented_focus_key(), Some("tune-find"));
    desk.click("tune-account-off");
    assert_eq!(desk.asked(), Vec::<Value>::new());
    assert!(desk.shows("tune-list"));
    desk.click("tune-find");
    desk.key(Key::Text("other".into()));
    assert!(desk.shows("tune-account-other") && !desk.shows("tune-account-") && !desk.shows("tune-agent-codex"));
    desk.click("tune-add-account");
    assert!(desk.rt.state.state.desk.ui().settings_open);
    assert_eq!(desk.rt.state.state.desk.ui().settings_section, SettingsSection::Accounts);
    assert!(!desk.rt.state.menus.is_open());
}

#[test]
fn an_account_claude_refuses_is_greyed_until_it_signs_in_again() {
    let mut desk = Desk::open(json!({}), json!({}));
    let accounts = |expired: bool| {
        let quota = json!({"fiveHour":0.2,"resetsAt":null,"windows":[]});
        json!({"t":"accounts","accounts":[{"id":"","name":"","loggedIn":true},{"id":"other","name":"Other","loggedIn":true,"expired":expired,"quota":quota}]})
    };
    desk.hears(accounts(true));
    desk.hover("tune-account");
    let said = |desk: &Desk, words: &str| desk.rt.accessibility_json().to_string().contains(words);
    assert!(said(&desk, &format!("Other, {}", t().common.accounts.expired)) && !desk.shows("tune-meter-other"));
    desk.click("tune-account-other");
    assert_eq!(desk.asked(), Vec::<Value>::new());
    desk.hears(accounts(false));
    assert!(!said(&desk, t().common.accounts.expired) && desk.shows("tune-meter-other"));
    desk.click("tune-account-other");
    assert_eq!(desk.asked(), [json!({"t":"sessionAccount","sessionId":"a","account":"other"})]);
}

#[test]
fn an_agent_is_not_offered_in_a_folder_that_is_not_trusted() {
    let mut desk = Desk::open(json!({"untrusted":true}), codex(json!({})));
    desk.hears(three_accounts());
    desk.hover("tune-account");
    desk.click("tune-agent-codex");
    assert_eq!(desk.asked(), Vec::<Value>::new());
    desk.session(json!({}), codex(json!({})));
    desk.click("tune-agent-codex");
    assert_eq!(desk.asked(), [json!({"t":"switchProvider","sessionId":"a","to":"codex"})]);
}

#[test]
fn an_agent_has_its_own_models_and_options_and_none_of_claude_s() {
    let details = json!({
        "models": [{"id":"known","name":"Known"}],
        "options": [
            {"id":"thought","name":"Thought","category":"thought_level","current":"low","values":[{"id":"low","name":"Low"},{"id":"high","name":"High"}]},
            {"id":"speed","name":"Speed","category":"speed","current":"off","values":[{"id":"off","name":"Off"},{"id":"fast","name":"Fast"}]},
            {"id":"mode","name":"Mode","current":"a","values":[{"id":"a","name":"A"},{"id":"b","name":"B"},{"id":"c","name":"C"}]},
            {"id":"style","name":"Style","current":"plain","values":[{"id":"plain","name":"Plain and simple"},{"id":"long","name":"Long"}]}
        ]
    });
    let session = json!({"provider":"codex","providerModels":{"codex":"private-model"},"providerOptions":{"codex":{"speed":"fast","mode":"b"}}});
    let mut desk = Desk::open(session, codex(details));
    for never in ["tune-fast", "tune-ultracode", "tune-effort-auto", "tune-effort-max"] {
        assert!(!desk.shows(never), "{never}");
    }
    desk.hover("tune-model");
    assert!(desk.shows("tune-model-") && desk.shows("tune-model-private-model"));
    desk.click("tune-model-known");
    desk.click("tune-effort-high");
    desk.click("tune-switch-speed");
    desk.click("tune-option-mode-b");
    desk.click("tune-option-mode-c");
    desk.click("tune-option-style");
    desk.click("tune-option-style-long");
    assert_eq!(
        desk.asked(),
        [
            json!({"t":"tune","sessionId":"a","model":"known"}),
            json!({"t":"tune","sessionId":"a","options":{"thought":"high"}}),
            json!({"t":"tune","sessionId":"a","options":{"speed":"off"}}),
            json!({"t":"tune","sessionId":"a","options":{"mode":"c"}}),
            json!({"t":"tune","sessionId":"a","options":{"style":"long"}}),
        ],
        "the value it already has is not sent"
    );
}

#[test]
fn a_typed_model_is_sent_once_on_enter_or_when_the_panel_is_left() {
    let session = json!({"provider":"codex","providerModels":{"codex":"old-model"}});
    let mut desk = Desk::open(session, codex(json!({"models":[]})));
    assert_eq!(desk.rt.presented_focus_key(), Some("tune-model-input"));
    desk.rt.update(|app, _| app.menus.typed.model.replace_text("new-model"));
    desk.key(Key::Enter);
    desk.click("elsewhere");
    assert_eq!(desk.asked(), [json!({"t":"tune","sessionId":"a","model":"new-model"})]);

    desk.click("tune-trigger");
    desk.rt.update(|app, _| app.menus.typed.model.replace_text("another"));
    desk.click("elsewhere");
    assert_eq!(desk.asked(), [json!({"t":"tune","sessionId":"a","model":"another"})]);
}

#[test]
fn escape_closes_all_and_a_press_elsewhere_closes_and_still_counts() {
    let mut desk = Desk::open(json!({}), json!({}));
    desk.hover("tune-model");
    desk.key(Key::Escape);
    assert!(!desk.rt.state.menus.is_open());
    assert_eq!(desk.rt.presented_focus_key(), Some("tune-trigger"));
    desk.click("tune-trigger");
    assert!(desk.rt.state.menus.is_open());
    desk.click("elsewhere");
    assert!(!desk.rt.state.menus.is_open());
    assert_eq!(desk.rt.state.state.desk.ui().project, "/elsewhere");
    desk.click("tune-trigger");
    desk.click("tune-trigger");
    assert!(!desk.rt.state.menus.is_open(), "its button closes it too");
}

#[test]
fn tab_goes_through_the_panel_without_closing_it() {
    let mut desk = Desk::open(json!({}), json!({}));
    assert_eq!(desk.rt.presented_focus_key(), Some("tune-model"));
    desk.key(Key::Tab);
    assert_eq!(desk.rt.presented_focus_key(), Some("tune-effort-auto"));
    assert!(desk.rt.state.menus.is_open());
}

#[test]
fn the_panel_closes_with_its_session() {
    let mut desk = Desk::open(json!({}), json!({}));
    desk.hears(json!({"t":"hello","sessions":[]}));
    assert!(!desk.rt.state.menus.is_open());
}

#[test]
fn in_a_small_window_the_panel_and_its_list_stay_whole() {
    let mut desk = Desk::sized(view, (700.0, 260.0));
    desk.session(json!({}), json!({}));
    desk.click("tune-trigger");
    desk.hover("tune-model");
    for key in ["tune-panel", "tune-list"] {
        let [x, y, w, h] = desk.rect(key);
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 700.5 && y + h <= 260.5, "{key}: {x} {y} {w} {h}");
    }
}

#[test]
fn a_usage_whose_reset_has_passed_reads_empty() {
    let mut desk = Desk::open(json!({}), codex(json!({})));
    let mut accounts = three_accounts();
    accounts["accounts"][0]["quota"] = json!({"fiveHour":0.8,"resetsAt":1.0,"windows":[],"seenAt":1.0});
    desk.hears(accounts);
    let app = &desk.rt.state;
    let read = read(app, &Tuning::of(&app.state.sessions()[0]));
    let shown = short_usage(read.own_account.expect("the account"), read.now);
    assert_eq!(shown, format!("5 h · {}", (t().common.percent)(0.0)));
}

thread_local! {
    static TOLD: RefCell<Vec<Tuned>> = const { RefCell::new(vec![]) };
}

/// The panel of a session about to start: nothing is sent, the screen keeps what was chosen.
fn new_session(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    let tuning = |_: &Snowkite| {
        let provider = Some(ProviderChoice { value: "claude".into(), ..Default::default() });
        Some(Tuning { isolated: Some(false), account: Some(AccountChoice::default()), provider, permission_mode: PermissionMode::Auto, ..Default::default() })
    };
    let told = |_: &mut Snowkite, tuned: Tuned, _: &mut Tx| TOLD.with_borrow_mut(|told| told.push(tuned));
    col().w_full().h_full().child(el().grow(1.0)).child(row().padding(20.0).children(tune_menu(app, "tune", tuning, told)))
}

#[test]
fn a_new_session_is_tuned_by_its_screen() {
    let mut desk = Desk::sized(|app, cx| crate::frame(new_session, app, cx), (1200.0, 800.0));
    desk.session(json!({}), json!({}));
    desk.click("tune-trigger");
    desk.click("tune-isolate");
    desk.click("tune-permissions-manual");
    assert_eq!(desk.asked(), Vec::<Value>::new());
    let mode = Tuned::Change(TuneChange { permission_mode: Some(PermissionMode::Manual), ..Default::default() });
    assert_eq!(TOLD.take(), [Tuned::Isolated(true), mode]);
}
