//! A picture of the Swarm page with made up agents at work, no window opened (`ASLEEP=1`: the sessions left alone; `FAILS=1`:
//! the tests stopped):
//!
//!   cargo run -p snowkite-rune --features tooling --example swarm_plate -- <pipelines> <sessions> --snap <file.png> --realtime --at <seconds>

#[cfg(feature = "tooling")]
fn main() -> Result<(), String> {
    use futures::channel::mpsc::unbounded;
    use serde_json::json;
    use snowkite_core::net::link::{self, Link, News};
    use snowkite_core::protocol;
    use snowkite_rune::{Snowkite, app};

    const USAGE: &str = "swarm_plate <pipelines> <sessions> --snap <file.png> --realtime --at <seconds>";
    let mut given = std::env::args().skip(1);
    let mut count = || given.next().and_then(|count| count.parse::<usize>().ok()).ok_or(USAGE);
    let (pipelines, sessions) = (count()?, count()?);
    let flags: Vec<String> = given.collect();
    if !flags.iter().any(|flag| flag == "--snap") {
        return Err(USAGE.into());
    }
    let (outbox, _unheard) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up"))?);
    let (says, news) = unbounded();
    let hear = move |message: serde_json::Value| {
        let message = protocol::parse(&message.to_string()).expect("a message");
        let _ = says.unbounded_send(News::Message(Box::new(message)));
    };
    let mut snowkite = Snowkite::new(outbox, news, None, None);
    snowkite.state.restore([("view".to_owned(), json!("swarm"))].into());
    std::thread::spawn(move || {
        for turn in 0..1000 {
            made_up::messages(pipelines, sessions, turn).into_iter().for_each(&hear);
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
    });
    app(snowkite).args(flags).run();
    Ok(())
}

/// Without Rune's headless tools a release build would open a window.
#[cfg(not(feature = "tooling"))]
fn main() -> Result<(), String> {
    Err("a build with --features tooling".to_owned())
}

#[cfg(feature = "tooling")]
mod made_up {
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::{Value, json};

    /// An agent: its name, its job and what it says.
    type Step = (&'static str, &'static str, &'static str);
    type Stages = &'static [&'static [Step]];

    const RELEASE: Stages = &[
        &[("Changelog", "Writes the notes", "Writes the notes of 31 commits.")],
        &[("iOS", "store", "Uploads the build."), ("Android", "store", "Signs the app.")],
        &[("QA", "Tests", "Test 48 of 121.")],
        &[("Ship", "deploy", "Sends to 10 %.")],
    ];
    const FEATURE: Stages = &[
        &[("Spec", "plan", "Writes 9 rules.")],
        &[("Builder", "code", "Writes checkout.tsx.")],
        &[("Security", "health", "Tries 12 attacks."), ("Design", "design", "Checks 6 screens."), ("Review", "review", "Reads the diff.")],
        &[("Ship", "deploy", "Opens the pull request.")],
    ];
    const DOCS: Stages = &[
        &[("Extract", "data", "Finds 412 strings.")],
        &[("Spanish", "translate", "388 of 412."), ("Japanese", "translate", "350 of 412."), ("German", "translate", "402 of 412.")],
        &[("Proofread", "legal", "Reads page 14.")],
        &[("Publish", "deploy", "Builds the site.")],
    ];
    const FIX: Stages = &[
        &[("Repro", "research", "Sees the bug twice.")],
        &[("Fix", "code", "Changes session.ts.")],
        &[("Tests", "test", "Runs 64 tests."), ("Review", "review", "Checks the cookie.")],
        &[("Merge", "merge", "Merges to main.")],
    ];
    const PIPELINES: &[(&str, Stages)] = &[("Saved addresses", FEATURE), ("Release 4.2", RELEASE), ("Login loop on Safari", FIX), ("Docs in 3 languages", DOCS)];
    const SESSIONS: &[(&str, &str, &[&str])] = &[
        ("API v2", "Runs cargo test.", &["Explorer", "Tester"]),
        ("Landing page design", "Writes hero.tsx.", &["Copy", "Images", "SEO store"]),
        ("Weekly data report", "Queries 7 days.", &["Revenue price", "Traffic data"]),
        ("Stripe webhook prices", "Replays 20 events.", &["Explorer", "Tester"]),
        ("Onboarding growth", "Measures step 3.", &["Designer ui", "Copy", "Tester"]),
        ("Crash monitor", "Reads 14 traces.", &["Explorer", "Fix parser"]),
        ("Search engine", "Writes the index.", &["Research"]),
        ("Email templates", "", &[]),
        ("Pricing test", "", &[]),
        ("Load test", "", &[]),
        ("Terms update legal", "", &[]),
        ("Roadmap plan", "", &[]),
    ];

    fn session(id: &str, name: &str, now: f64) -> Value {
        json!({
            "id": id, "name": name, "title": name, "cwd": "/app", "state": "wait", "lastMessage": "", "permissions": [], "subagents": [],
            "turns": 1, "lastSeq": 0, "createdAt": now - 1e6, "stateSince": if id.starts_with("run") { now } else { now - 1e6 },
        })
    }

    pub fn messages(pipelines: usize, sessions: usize, turn: usize) -> Vec<Value> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64() * 1000.0);
        let (mut all, mut runs) = (vec![], vec![]);
        for at in 0..pipelines {
            let (name, stages) = PIPELINES[at % PIPELINES.len()];
            let run = format!("run-{at}");
            let working = (at * 2 + 1 + turn / 2) % (stages.len() + 1);
            let member = |own: &str| json!({ "runId": run, "teamId": "t", "name": name, "member": own });
            let (mut members, mut steps) = (vec![], vec![]);
            let mut lead = session(&format!("{run}-lead"), "Lead", now);
            lead["team"] = member("lead");
            all.push(lead);
            for (rank, stage) in stages.iter().enumerate() {
                let before: Vec<&str> = rank.checked_sub(1).map(|before| stages[before].iter().map(|step| step.0).collect()).unwrap_or_default();
                for (name, job, says) in *stage {
                    members.push(json!({ "id": name, "name": name, "job": job, "after": before }));
                    let (step, state) = match rank {
                        rank if rank <= working && *name == "Tests" && std::env::var("FAILS").is_ok() => ("failed", "wait"),
                        rank if rank < working => ("done", "wait"),
                        rank if rank == working => ("started", "work"),
                        _ => ("waiting", "wait"),
                    };
                    let id = format!("{run}-{name}");
                    steps.push(json!({ "memberId": name, "step": step, "sessionId": id }));
                    let mut own = session(&id, name, now);
                    (own["team"], own["state"], own["lastMessage"]) = (member(name), json!(state), json!(says));
                    all.push(own);
                }
            }
            let crew = json!({ "lead": { "name": "Lead" }, "cwd": "/app", "members": members });
            runs.push(json!({
                "id": run, "teamId": "t", "teamName": name, "at": at, "task": "", "leadSessionId": format!("{run}-lead"), "members": steps, "crew": crew,
            }));
        }
        for at in 0..sessions {
            let (name, says, helpers) = SESSIONS[at % SESSIONS.len()];
            let mut own = session(&format!("s{at}"), name, now);
            if !says.is_empty() && std::env::var("ASLEEP").is_err() {
                let helpers: Vec<Value> = helpers.iter().take(1 + (turn + at) % 3).map(|name| json!({ "id": name, "name": name, "type": "" })).collect();
                (own["state"], own["lastMessage"], own["subagents"]) = (json!("work"), json!(says), json!(helpers));
            }
            if at == 3 && std::env::var("ASLEEP").is_err() {
                own["state"] = json!("perm");
                own["permissions"] = json!([{ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "npm run migrate", "canAlways": true }]);
            }
            all.push(own);
        }
        vec![
            json!({ "t": "hello", "sessions": all, "onboarded": true, "preferences": { "language": "en", "windowStyle": std::env::var("STYLE").unwrap_or("classic".into()) }, "claude": { "found": true } }),
            json!({ "t": "teams", "state": { "teams": [], "runs": runs } }),
        ]
    }
}
