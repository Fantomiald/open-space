//! The old `triggers.test.ts`: what a trigger says, how it is kept, its history.

use std::fs;

use serde_json::{Value, json};
use shared::automation::triggers::{hooks_address_of, no_restrict, parse_allow_rules, parse_restrict, parse_run_tune, parse_trigger_input};
use shared::types::{AccountsBrowser, Effort, Num, OrEmpty, TriggerAuthor, TriggerError, TriggerRestrict};

use super::*;

/// What the trigger read from these fields over `base` says of `field`, or why it was refused.
fn read(fields: Value, base: &TriggerInput) -> Result<TriggerInput, TriggerError> {
    let mut raw = json!({ "name": "Arcade", "cwd": "/work", "prompt": "/tz-arcade", "kind": "cron" });
    for (key, value) in fields.as_object().expect("fields") {
        raw[key] = value.clone();
    }
    parse_trigger_input(&raw, base)
}

fn refusal(fields: Value) -> Option<TriggerError> {
    parse_trigger_input(&raw(fields), &default_trigger()).err()
}

/// keeps an http(s) address without its trailing slash, empty for none, and refuses anything else
#[test]
fn keeps_an_http_address() {
    assert_eq!(hooks_address_of(" https://hooks.example.com/ ").as_deref(), Some("https://hooks.example.com"));
    assert_eq!(hooks_address_of("https://x.ngrok-free.app/open-space").as_deref(), Some("https://x.ngrok-free.app/open-space"));
    assert_eq!(hooks_address_of("").as_deref(), Some(""));
    for bad in ["hooks.example.com", "ftp://x.example", "https://x.example/?a=1", "https://x.example/#a", "https://me:pw@x.example", "javascript:alert(1)"] {
        assert_eq!(hooks_address_of(bad), None, "{bad}");
    }
}

/// checks what a trigger says: a name, a folder, a prompt, a valid schedule, no unsafe mode
#[test]
fn checks_what_a_trigger_says() {
    // the page's messages are checked by web/messages, with the same function
    assert_eq!(refusal(json!({})), None);
    assert_eq!(refusal(json!({ "name": " " })), Some(TriggerError::Name));
    assert_eq!(refusal(json!({ "cron": "61 * * * *" })), Some(TriggerError::Cron));
    assert_eq!(refusal(json!({ "permissionMode": "bypassPermissions" })), Some(TriggerError::Mode));
    assert_eq!(refusal(json!({ "permissionMode": "dontAsk" })), Some(TriggerError::Mode));
    assert_eq!(refusal(json!({ "role": "../escape" })), Some(TriggerError::Role));
    let hook = parse_trigger_input(&raw(json!({ "kind": "webhook", "cron": "0 8 * * *" })), &default_trigger()).expect("a trigger");
    assert_eq!(hook.cron, "");
    assert_eq!(
        parse_allow_rules(&json!("Edit\nBash(git add *), Bash(git commit -m \"a, b\")\nEdit")),
        Some(vec!["Edit".into(), "Bash(git add *)".into(), "Bash(git commit -m \"a, b\")".into()])
    );
    assert_eq!(parse_allow_rules(&json!(["Bash(rm -rf /) ; x)"])), None);
    assert_eq!(parse_allow_rules(&json!(["--dangerously-skip-permissions"])), None);
    assert_eq!(refusal(json!({ "allowedTools": ["Edit", "../x"] })), Some(TriggerError::Rules));
}

/// takes the browser of its runs, the setting's when left out or unknown
#[test]
fn takes_the_browser_of_its_runs() {
    let of = |fields: Value, base: &TriggerInput| read(fields, base).expect("a trigger").browser.0;
    let none = default_trigger();
    assert_eq!(of(json!({}), &none), None);
    assert_eq!(of(json!({ "browser": "chrome" }), &none), Some(AccountsBrowser::Chrome));
    assert_eq!(of(json!({ "browser": "firefox" }), &none), None);
    let chrome = TriggerInput { browser: OrEmpty(Some(AccountsBrowser::Chrome)), ..default_trigger() };
    assert_eq!(of(json!({}), &chrome), Some(AccountsBrowser::Chrome), "kept when not given");
    assert_eq!(of(json!({ "browser": "" }), &chrome), None, "back to the setting");
}

/// takes the effort of its runs, Claude Code's own when left out, and refuses one Claude Code does not take
#[test]
fn takes_the_effort_of_its_runs() {
    let of = |fields: Value, base: &TriggerInput| read(fields, base).map(|input| input.effort.0);
    let none = default_trigger();
    assert_eq!(of(json!({}), &none), Ok(None));
    assert_eq!(of(json!({ "effort": "high" }), &none), Ok(Some(Effort::High)));
    assert_eq!(of(json!({ "effort": "ultra" }), &none), Err(TriggerError::Effort));
    assert_eq!(of(json!({ "effort": 3 }), &none), Err(TriggerError::Effort));
    let high = TriggerInput { effort: OrEmpty(Some(Effort::High)), ..default_trigger() };
    assert_eq!(of(json!({}), &high), Ok(Some(Effort::High)), "kept when not given");
    assert_eq!(of(json!({ "effort": "" }), &high), Ok(None), "back to Claude Code's own");
    assert_eq!(of(json!({}), &none), Ok(None), "a trigger saved before efforts");
}

/// takes the agent of its runs, Claude when left out or "claude", and refuses one that is not an agent
#[test]
fn takes_the_agent_of_its_runs() {
    let of = |fields: Value, base: &TriggerInput| read(fields, base).map(|input| input.provider);
    let none = default_trigger();
    let codex = Ok(Some("codex".to_owned()));
    assert_eq!(of(json!({}), &none), Ok(None), "a trigger saved before runs on Claude");
    assert_eq!(of(json!({ "provider": "codex" }), &none), codex);
    assert_eq!(of(json!({ "provider": "claude" }), &none), Ok(None));
    assert_eq!(of(json!({ "provider": "copilot" }), &none), Err(TriggerError::Invalid));
    let on_codex = TriggerInput { provider: Some("codex".into()), ..default_trigger() };
    assert_eq!(read(json!({ "provider": "codex", "role": "reviewer" }), &none).expect("a trigger").role, "reviewer", "the role stays on an agent");
    assert_eq!(of(json!({}), &on_codex), codex, "kept when not given");
    assert_eq!(of(json!({ "provider": "" }), &on_codex), Ok(None), "back to Claude");
    let written = serde_json::to_value(read(json!({}), &none).expect("a trigger")).expect("JSON");
    assert!(written.get("provider").is_none(), "none in the file for Claude");
    let tune = |fields: Value| parse_run_tune(&fields).map(|tune| tune.provider);
    assert_eq!(tune(json!({ "provider": "gemini" })), Ok(Some("gemini".into())));
    assert_eq!(tune(json!({ "provider": "claude" })), Ok(Some("claude".into())));
    assert_eq!(tune(json!({ "provider": "nope" })), Err(TriggerError::Invalid));
}

/// takes an agent's own model ids ("provider/model", "name:tag"), and a local model's "name:tag" on Claude
#[test]
fn takes_an_agent_s_own_model_ids() {
    let model = |fields: Value| read(fields, &default_trigger()).map(|input| input.model);
    let ok = |name: &str| Ok(name.to_owned());
    assert_eq!(model(json!({ "provider": "opencode", "model": "opencode/big-pickle" })), ok("opencode/big-pickle"));
    assert_eq!(model(json!({ "provider": "custom", "model": "qwen3:8b" })), ok("qwen3:8b"));
    assert_eq!(model(json!({ "model": "qwen3:8b" })), ok("qwen3:8b"), "an Ollama account under Claude Code");
    assert_eq!(model(json!({ "model": "anthropic/claude" })), Err(TriggerError::Model), "no provider path on Claude");
    assert_eq!(model(json!({ "provider": "codex", "model": "gpt x" })), Err(TriggerError::Model));
    let tune = |fields: Value| parse_run_tune(&fields).map(|tune| (tune.provider, tune.model));
    assert_eq!(tune(json!({ "provider": "opencode", "model": "opencode/big-pickle" })), Ok((Some("opencode".into()), Some("opencode/big-pickle".into()))));
    assert_eq!(tune(json!({ "model": "opencode/big-pickle" })), Ok((None, Some("opencode/big-pickle".into()))), "the trigger may be on an agent");
    assert_eq!(tune(json!({ "provider": "claude", "model": "anthropic/claude" })), Err(TriggerError::Model));
}

/// takes a cost cap and a time cap, both optional, within bounds
#[test]
fn takes_a_cost_cap_and_a_time_cap() {
    let caps = |fields: Value, base: &TriggerInput| {
        let input = parse_trigger_input(&raw(fields), base).expect("a trigger");
        (input.max_cost.0, input.max_minutes.0)
    };
    let none = default_trigger();
    assert_eq!(caps(json!({}), &none), (0.0, 0.0), "no cap by default");
    assert_eq!(caps(json!({ "maxCost": "2.504", "maxMinutes": 45.4 }), &none), (2.5, 45.0));
    assert_eq!(caps(json!({ "maxCost": 1e9, "maxMinutes": -3 }), &none), (1000.0, 0.0), "capped at the highest, a negative one left out");
    let kept = TriggerInput { max_minutes: Num(30.0), ..input() };
    assert_eq!(parse_trigger_input(&json!({ "maxMinutes": "soon" }), &kept).expect("a trigger").max_minutes, Num(30.0), "what does not fit leaves it as it was");
}

/// takes restrictions that only turn things off: plugins, MCP servers, CLAUDE.md files, skills, auto memory
#[test]
fn takes_restrictions_that_only_turn_things_off() {
    let mut before = serde_json::to_value(input()).expect("JSON");
    before.as_object_mut().expect("an object").remove("restrict");
    let plain = parse_trigger_input(&before, &default_trigger()).expect("a trigger");
    assert_eq!(plain.restrict, no_restrict(), "none for a trigger saved before them");
    let restrict = json!({ "plugins": ["*", "ecc@ecc", "ecc@ecc"], "mcpServers": ["github", "plugin:ecc:chrome-devtools", "claude.ai Gmail"],
        "claudeMd": ["/tmp/work/CLAUDE.md", "/tmp/notes/**", "**/legacy/CLAUDE.md", "C:\\work\\CLAUDE.md"], "skills": ["deploy", "deploy", "anthropic-skills:pdf", "web_check.v2"], "autoMemoryOff": true });
    let full = parse_trigger_input(&raw(json!({ "restrict": restrict })), &default_trigger()).expect("a trigger");
    let mut kept = restrict.clone();
    kept["plugins"] = json!(["*", "ecc@ecc"]);
    kept["skills"] = json!(["deploy", "anthropic-skills:pdf", "web_check.v2"]);
    assert_eq!(serde_json::to_value(&full.restrict).expect("JSON"), kept, "kept as given, without repeats");
    let older = parse_restrict(&json!({ "plugins": ["*"], "mcpServers": [], "claudeMd": [], "autoMemoryOff": true }), &no_restrict());
    assert_eq!(older, Ok(TriggerRestrict { plugins: vec!["*".into()], auto_memory_off: true, ..no_restrict() }), "saved before skills");
    let kept = parse_trigger_input(&json!({ "restrict": { "autoMemoryOff": false } }), &full).expect("a trigger").restrict;
    assert_eq!((kept.plugins.len(), kept.claude_md.len(), kept.auto_memory_off), (2, 4, false));
    assert_eq!(parse_restrict(&json!({ "plugins": [] }), &full.restrict), Ok(TriggerRestrict { plugins: Vec::new(), ..full.restrict.clone() }), "an empty list clears it");
}

/// refuses a restriction of the wrong shape, an empty name, or anything that would turn something on
#[test]
fn refuses_a_restriction_of_the_wrong_shape() {
    let refused = |restrict: Value| refusal(json!({ "restrict": restrict }));
    for wrong in [
        json!(null),
        json!([]),
        json!("plugins"),
        json!({ "plugins": "ecc@ecc" }),
        json!({ "plugins": { "ecc@ecc": true } }),
        json!({ "enabledPlugins": { "ecc@ecc": true } }),
        json!({ "autoMemoryEnabled": true }),
        json!({ "autoMemoryOff": "yes" }),
        json!({ "autoMemoryOff": 1 }),
        json!({ "skillOverrides": { "deploy": "on" } }),
        json!({ "skills": { "deploy": "off" } }),
        json!({ "disableBundledSkills": true }),
    ] {
        assert_eq!(refused(wrong.clone()), Some(TriggerError::Restrict), "{wrong}");
    }
    let lists: [(&str, Vec<Value>); 4] = [
        ("plugins", vec![json!(""), json!("ecc"), json!(" ecc@ecc"), json!("@ecc"), json!(42), json!("a@b@c")]),
        ("mcpServers", vec![json!(""), json!(" github"), json!("git hub "), json!(true), json!("x".repeat(101))]),
        ("claudeMd", vec![json!(""), json!("CLAUDE.md"), json!("~/CLAUDE.md"), json!("./CLAUDE.md"), json!("/tmp/a\nb"), json!(format!("/{}", "x".repeat(500)))]),
        ("skills", vec![json!(""), json!(" deploy"), json!("de ploy"), json!("/deploy"), json!("a:b:c"), json!("deploy:"), json!(7), json!("x".repeat(101))]),
    ];
    for (key, names) in lists {
        for name in names {
            let restrict = json!({ key: [name] });
            assert_eq!(refused(restrict.clone()), Some(TriggerError::Restrict), "{restrict}");
        }
    }
    let servers = |count: usize| json!({ "mcpServers": (0..count).map(|at| format!("server-{at}")).collect::<Vec<_>>() });
    assert_eq!(refused(servers(51)), Some(TriggerError::Restrict), "50 at most");
    assert_eq!(refused(servers(50)), None);
    for name in ["open-space", "playwright", "shared-browser", "claude-in-chrome", "tester-browser-2", "tester-shared-4"] {
        assert_eq!(refused(json!({ "mcpServers": ["github", name] })), Some(TriggerError::OwnServer), "{name}");
    }
}

/// keeps triggers in a private file, inside the allowed folders only
#[test]
fn keeps_triggers_in_a_private_file() {
    let it = setup();
    let outside = TriggerInput { cwd: "/elsewhere".into(), ..input() };
    assert_eq!(it.triggers.save(None, outside, None).expect("saved"), Err(TriggerError::Folder));
    let saved = it.add(input());
    assert!(saved.id.len() == 16 && saved.id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()), "{}", saved.id);
    assert!(saved.token.expose().len() >= 43);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&it.file).expect("the file").permissions().mode() & 0o777, 0o600);
    }
    let stored: Value = serde_json::from_str(&fs::read_to_string(&it.file).expect("the file")).expect("JSON");
    assert_eq!(stored["triggers"][0]["name"], "Recap");
    assert_eq!(it.change(&saved.id, named("Morning")).token, saved.token, "its token stays");
    assert_eq!(it.triggers.save(Some("nope0000"), input(), None).expect("saved"), Err(TriggerError::Unknown));
}

/// Not in the old tests: a change that cannot be written is said, not lost without a word.
#[test]
fn says_when_it_cannot_write() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("triggers.json");
    fs::create_dir(&file).expect("a folder in the way");
    fs::write(file.join("kept"), "").expect("written");
    let it = on(file, at(11, 9, 8, 0, 5));
    assert!(it.triggers.save(None, input(), None).is_err());
    assert_eq!(it.office.logged.borrow().len(), 1);
    assert!(it.office.logged.borrow()[0].starts_with("cannot save the triggers: "), "{:?}", it.office.logged);
}

/// Not in the old tests: a file that cannot be read is moved aside, so that the next write replaces nothing.
#[test]
fn moves_aside_a_file_it_cannot_read() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("triggers.json");
    fs::write(&file, "{\"triggers\":[").expect("written");
    let it = on(file, at(11, 9, 8, 0, 5));
    it.triggers.load();
    assert!(it.triggers.list().is_empty());
    it.add(input());
    let kept: Vec<_> =
        fs::read_dir(folder.path()).expect("the folder").map(|entry| entry.expect("an entry").path()).filter(|path| path.to_string_lossy().contains(".corrupt-")).collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(fs::read_to_string(&kept[0]).expect("the old file"), "{\"triggers\":[");
    assert_eq!(it.office.logged.borrow().len(), 1);
}

/// takes the triggers its runs may start: trigger ids without repeats, none for a trigger saved before
#[test]
fn takes_the_triggers_its_runs_may_start() {
    let mut before = serde_json::to_value(input()).expect("JSON");
    before.as_object_mut().expect("an object").remove("mayStart");
    assert!(parse_trigger_input(&before, &default_trigger()).expect("a trigger").may_start.is_empty(), "none for a trigger saved before the field");
    let listed = parse_trigger_input(&raw(json!({ "mayStart": ["worker0001", "worker0002", "worker0001"] })), &default_trigger()).expect("a trigger");
    assert_eq!(listed.may_start, ["worker0001", "worker0002"], "kept as given, without repeats");
    assert_eq!(parse_trigger_input(&json!({ "enabled": false }), &listed).expect("a trigger").may_start.len(), 2, "kept when not given");
    assert!(parse_trigger_input(&json!({ "mayStart": [] }), &listed).expect("a trigger").may_start.is_empty(), "an empty list clears it");
    let many: Vec<String> = (0..201).map(|at| format!("worker{at:04}")).collect();
    for wrong in [json!("worker0001"), json!([42]), json!(["../escape"]), json!(["short"]), json!([""]), json!(many)] {
        assert_eq!(refusal(json!({ "mayStart": wrong })), Some(TriggerError::MayStart), "{wrong}");
    }
}

/// keeps in mayStart only the other triggers that exist, and forgets a trigger once it is deleted
#[test]
fn keeps_in_may_start_only_the_triggers_that_exist() {
    let it = setup();
    let worker = it.add(named("Worker"));
    let coordinator = |may: &[&str]| TriggerInput { may_start: may.iter().map(|id| (*id).to_owned()).collect(), ..named("Coordinator") };
    let saved = it.add(coordinator(&[&worker.id, "unknown00001"]));
    assert_eq!(saved.input.may_start, [worker.id.as_str()], "an id that is no trigger is dropped");
    let own = it.change(&saved.id, coordinator(&[&worker.id, &saved.id]));
    assert_eq!(own.input.may_start, [worker.id.as_str()], "nor its own");
    let back = it.change(&worker.id, TriggerInput { may_start: vec![saved.id.clone()], ..named("Worker") });
    assert_eq!(back.input.may_start, [saved.id.as_str()], "a worker may wake its coordinator");
    assert!(it.triggers.remove(&worker.id, TriggerAuthor::Page).expect("saved"));
    assert!(it.triggers.get(&saved.id).expect("still there").input.may_start.is_empty(), "a deleted trigger leaves the lists");
}

fn session() -> TriggerAuthor {
    TriggerAuthor::Session { name: "Hugo".into() }
}

fn prompted(prompt: &str) -> TriggerInput {
    TriggerInput { prompt: prompt.into(), ..input() }
}

/// The versions of a trigger: who made the change, and the prompt it replaced.
fn versions(it: &Setup, id: &str) -> Vec<(TriggerAuthor, String)> {
    let versions = it.triggers.versions();
    versions.get(id).map_or_else(Vec::new, |versions| versions.iter().map(|version| (version.by.clone(), version.input.prompt.clone())).collect())
}

/// keeps the version a change from outside the page replaces, never one of the page nor a switch on or off
#[test]
fn keeps_the_version_a_change_from_outside_replaces() {
    let it = setup();
    let id = it.triggers.save(None, input(), Some(session())).expect("saved").expect("accepted").id;
    assert!(it.triggers.versions().is_empty(), "a new trigger replaces nothing");
    let save = |input: TriggerInput, by: Option<TriggerAuthor>| it.triggers.save(Some(&id), input, by).expect("saved").expect("accepted");
    save(prompted("Typed in the page."), None);
    save(TriggerInput { enabled: false, ..prompted("Typed in the page.") }, Some(session()));
    assert!(it.triggers.versions().is_empty());
    save(TriggerInput { enabled: false, ..prompted("Sum up the week.") }, Some(session()));
    assert_eq!(versions(&it, &id), [(session(), "Typed in the page.".to_owned())]);
    for count in 0..12 {
        save(prompted(&format!("Version {count}")), Some(TriggerAuthor::External));
    }
    assert_eq!(versions(&it, &id).len(), 10, "ten versions at most");
    assert_eq!(versions(&it, &id)[0].1, "Version 10", "newest first");
}

/// goes back to Claude when saved or restored without an agent, and a change of agent is a new version
#[test]
fn goes_back_to_claude_without_an_agent() {
    let it = setup();
    let id = it.add(input()).id;
    it.office.now.set(1000.0);
    let on = |provider: &str| TriggerInput { provider: Some(provider.into()), ..input() };
    it.triggers.save(Some(&id), on("codex"), Some(TriggerAuthor::External)).expect("saved").expect("accepted");
    assert_eq!(it.triggers.get(&id).expect("there").input.provider.as_deref(), Some("codex"));
    assert_eq!(versions(&it, &id).len(), 1, "moving to an agent is a version");
    let restored = it.triggers.restore(&id, 1000.0).expect("saved").expect("restored");
    assert_eq!(restored.input.provider, None, "the version on Claude puts it back on Claude");
    it.change(&id, on("gemini"));
    it.change(&id, input());
    assert_eq!(it.triggers.get(&id).expect("there").input.provider, None, "saved without an agent: on Claude");
}

/// restores a version in one go, the one it replaces kept in turn, checked like any save
#[test]
fn restores_a_version_in_one_go() {
    let it = setup();
    let saved = it.add(input());
    it.office.now.set(1000.0);
    let pushed = TriggerInput { cwd: "/work/other".into(), ..prompted("Push to main.") };
    it.triggers.save(Some(&saved.id), pushed, Some(session())).expect("saved").expect("accepted");
    let version = it.triggers.versions().get(&saved.id).expect("a history")[0].at.0;
    let restored = it.triggers.restore(&saved.id, version).expect("saved").expect("restored");
    assert_eq!((restored.input.prompt.as_str(), restored.input.cwd.as_str(), &restored.token), ("Sum up yesterday.", "/work/app", &saved.token));
    assert_eq!(versions(&it, &saved.id), [(TriggerAuthor::Restore, "Push to main.".to_owned())], "the restored one leaves the history, the replaced one comes in");
    assert_eq!(it.triggers.restore(&saved.id, 42.0).expect("saved"), Err(TriggerError::Unknown));
    let outside = setup();
    let kept = outside.add(input());
    let moved = TriggerInput { cwd: "/work/app2".into(), ..input() };
    outside.triggers.save(Some(&kept.id), moved, Some(session())).expect("saved").expect("accepted");
    outside.office.no_folder.set(true);
    let version = outside.triggers.versions().get(&kept.id).expect("a history")[0].at.0;
    assert_eq!(outside.triggers.restore(&kept.id, version).expect("saved"), Err(TriggerError::Folder), "a folder no longer allowed is refused");
}

/// keeps a deleted trigger with who deleted it, restorable with its id and webhook address, its token never shown
#[test]
fn keeps_a_deleted_trigger() {
    let it = setup();
    let saved = it.add(hooked());
    let changed = TriggerInput { prompt: "Changed.".into(), ..hooked() };
    it.triggers.save(Some(&saved.id), changed, Some(session())).expect("saved").expect("accepted");
    assert!(it.triggers.remove(&saved.id, session()).expect("saved"));
    assert!(it.triggers.list().is_empty());
    let removed = it.triggers.removed();
    let entry = &removed[0];
    assert_eq!((&entry.by, entry.trigger.id.as_str(), entry.trigger.input.prompt.as_str()), (&session(), saved.id.as_str(), "Changed."));
    assert!(serde_json::to_value(entry).expect("JSON")["trigger"].get("token").is_none(), "the page never gets its token");
    assert_eq!(versions(&it, &saved.id).len(), 1, "its history goes with it");
    let restored = it.triggers.restore(&saved.id, entry.at.0).expect("saved").expect("restored");
    assert_eq!((&restored.id, &restored.token, restored.input.prompt.as_str()), (&saved.id, &saved.token, "Changed."));
    assert!(it.triggers.hook(&saved.id, saved.token.expose()).is_some(), "its webhook address still works");
    assert!(it.triggers.removed().is_empty());
    for count in 0..12 {
        let made = it.add(named(&format!("T{count}")));
        it.triggers.remove(&made.id, TriggerAuthor::Page).expect("saved");
    }
    assert_eq!(it.triggers.removed().len(), 10, "ten deleted triggers at most");
    assert_eq!(it.triggers.removed()[0].by, TriggerAuthor::Page);
}

/// keeps the history and the deleted triggers across a restart, and reads a file from before without them
#[test]
fn keeps_the_history_across_a_restart() {
    let it = setup();
    let saved = it.add(input());
    let gone = it.add(named("Gone"));
    it.triggers.save(Some(&saved.id), prompted("New."), Some(session())).expect("saved").expect("accepted");
    it.triggers.remove(&gone.id, TriggerAuthor::External).expect("saved");
    let reload = || {
        let again = on(it.file.clone(), it.office.now.get());
        again.triggers.load();
        again
    };
    let again = reload();
    assert_eq!(again.triggers.versions(), it.triggers.versions());
    assert_eq!(again.triggers.removed(), it.triggers.removed());
    assert_eq!(again.triggers.list(), it.triggers.list());
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&it.file).expect("the file")).expect("JSON");
    let top = stored.as_object_mut().expect("an object");
    top.remove("history");
    top.remove("deleted");
    for each in stored["triggers"].as_array_mut().expect("triggers") {
        each.as_object_mut().expect("a trigger").remove("once");
    }
    fs::write(&it.file, stored.to_string()).expect("written");
    let before = reload();
    assert!(before.triggers.versions().is_empty() && before.triggers.removed().is_empty());
    assert!(!before.triggers.list()[0].input.once);
}

/// A script with this command and folder, as a save gives it.
fn scripted(command: &str, cwd: &str, team: &str) -> TriggerInput {
    let fields = json!({ "team": team, "script": { "command": command, "cwd": cwd } });
    parse_trigger_input(&raw(fields), &default_trigger()).expect("a trigger")
}

/// runs in a folder of the allowed roots, its own or the trigger's
#[test]
fn runs_its_script_in_an_allowed_folder() {
    let test = setup();
    let cwd = |input: TriggerInput| test.add(input).input.script.map(|script| script.cwd);
    assert_eq!(cwd(scripted("x", "", "")), Some(String::new()), "the trigger's, followed when it moves");
    assert_eq!(cwd(scripted("x", "/work/tools", "")), Some("/work/tools".to_owned()));
    // a trigger that starts a pipeline has no folder of its own
    for refused in [scripted("x", "/etc", ""), scripted("x", "", "pipeline1")] {
        assert_eq!(test.triggers.save(None, refused, None).expect("written").err(), Some(TriggerError::Folder));
    }
    assert_eq!(cwd(scripted("x", "/work/app", "pipeline1")), Some("/work/app".to_owned()));
}

/// goes when a save has none, comes back with the version restored, and survives a reload
#[test]
fn a_script_taken_out_comes_back_with_its_version() {
    let test = setup();
    let id = test.add(scripted("check-news", "", "")).id;
    let kept = test.triggers.get(&id).expect("the trigger").input;
    test.triggers.save(Some(&id), TriggerInput { script: None, ..kept }, Some(TriggerAuthor::Page)).expect("saved").expect("accepted");
    assert_eq!(test.triggers.get(&id).and_then(|trigger| trigger.input.script), None);
    let version = test.triggers.versions().get(&id).expect("its versions")[0].at;
    test.triggers.restore(&id, version.0).expect("saved").expect("accepted");
    let command = |setup: &Setup| setup.triggers.get(&id).and_then(|trigger| trigger.input.script).map(|script| script.script.command);
    assert_eq!(command(&test), Some("check-news".to_owned()));
    let again = on(test.file.clone(), at(11, 9, 9, 0, 0));
    again.triggers.load();
    assert_eq!(again.triggers.get(&id), test.triggers.get(&id));
}

/// stops a run that waited for a place when the script changed meanwhile
#[test]
fn a_script_changed_stops_the_run_that_waited() {
    let test = setup();
    let fired = test.add(scripted("x", "", ""));
    assert_eq!(run_refusal(Some(&fired), &fired, &no_tune(), false), None);
    let mut changed = fired.clone();
    changed.input.script.as_mut().expect("a script").script.command = "y".to_owned();
    assert_eq!(run_refusal(Some(&changed), &fired, &no_tune(), false), Some(st().triggers.changed_while_waiting.to_owned()));
}

/// reads a script that was running when Snowkite stopped as failed
#[test]
fn a_script_cut_by_a_stop_is_read_as_failed() {
    let test = setup();
    let stored = json!({ "triggers": [], "runs": [{ "id": "abcdef0123", "triggerId": "abcdef4567", "at": 1, "source": "cron", "outcome": "script" }] });
    fs::write(&test.file, stored.to_string()).expect("written");
    test.triggers.load();
    let runs: Vec<(TriggerRunOutcome, Option<String>)> = test.triggers.recent_runs().into_iter().map(|run| (run.outcome, run.error)).collect();
    assert_eq!(runs, [(TriggerRunOutcome::Failed, Some(st().triggers.script_stopped.to_owned()))]);
}

/// load and save back equal (triggers)
#[test]
fn a_file_of_triggers_saved_without_scripts_is_written_back_the_same() {
    let test = setup_at(3.0);
    let stored = json!({
        "triggers": [{
            "name": "Recap", "cwd": "/work/app", "prompt": "Sum up.", "kind": "cron", "cron": "0 8 * * 1-5", "enabled": true, "role": "", "model": "", "effort": "",
            "permissionMode": "auto", "remote": true, "browser": "", "account": "", "allowedTools": [], "mayStart": [], "launchChoices": false, "team": "",
            "messengers": [], "notifyDone": true, "maxCost": 0, "maxMinutes": 0, "catchUp": false, "once": false, "spawned": "keep",
            "restrict": { "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": false }, "id": "abcdef0123", "token": "t".repeat(43), "createdAt": 1,
        }],
        "runs": [{ "id": "abcdef4567", "triggerId": "abcdef0123", "at": 2, "source": "cron", "outcome": "started", "sessionId": "s1", "end": "succeeded" }],
        "checkedAt": 3, "history": {}, "deleted": [],
    });
    fs::write(&test.file, stored.to_string()).expect("written");
    test.triggers.load();
    test.change("abcdef0123", test.triggers.get("abcdef0123").expect("the trigger").input);
    let saved: Value = serde_json::from_str(&fs::read_to_string(&test.file).expect("the file")).expect("JSON");
    assert_eq!(saved, stored);
}
