//! The merge queue: sessions' branches rebased, checked and landed one at a time. The check is a small script of the
//! test's folder: it writes down the commit it ran on, waits while `hold` is there and is red where `red.txt` is.

use serde_json::{Value, json};
use shared::types::{AttentionKind, CleanedBranch, Num, ProjectScripts};

use super::*;
use crate::git::worktrees::{BranchNote, set_branch_note};
use crate::i18n::st;

struct Project {
    world: World,
    repo: PathBuf,
    server: Server,
    /// the command of the project, and its limit in minutes
    check: (String, Option<f64>),
}

/// A repository with an identity of its own (the rebase is Snowkite's git) and a check.
async fn project() -> Project {
    let world = World::new();
    let repo = world.repository("garden");
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    let base = world.base.display().to_string();
    let script = format!(
        "echo \"$SNOWKITE_BRANCH $(git rev-parse HEAD)\" >> '{base}/checked'\nwhile [ -f '{base}/hold' ]; do sleep 0.02; done\nif [ -f red.txt ]; then echo 'boom: red.txt is there'; exit 1; fi\n"
    );
    write(world.base.join("check.sh"), &script);
    let check = (format!("sh '{base}/check.sh'"), None);
    let server = world.server().await;
    let project = Project { world, repo, server, check };
    project.configure(&project.server);
    project
}

impl Project {
    fn configure(&self, server: &Server) {
        let scripts = ProjectScripts { check: Some(self.check.0.clone()), check_minutes: self.check.1.map(Num), ..ProjectScripts::default() };
        let mut choices = server.deps.choices.borrow_mut();
        choices.scripts.insert(self.repo.display().to_string(), scripts);
    }

    fn check_is(&mut self, command: &str, minutes: Option<f64>) {
        self.check = (command.to_owned(), minutes);
        self.configure(&self.server);
    }

    /// Another server on the same folder, as after a stop.
    async fn again(&mut self) {
        self.server = self.world.server().await;
        self.configure(&self.server);
    }

    /// A new session on a branch of its own, its first turn under way; its process is the `number`th (from 0).
    async fn session(&self, name: &str, number: usize) -> String {
        let id = self.server.create(json!({ "cwd": self.repo, "name": name, "text": format!("work of {name}"), "isolate": {} })).await.id;
        self.server.ready(&id, number + 1).await;
        id
    }

    /// The same, with one commit of `files` and its turn over.
    async fn done(&self, name: &str, number: usize, files: &[(&str, &str)]) -> String {
        let id = self.session(name, number).await;
        self.commit(&id, files);
        self.server.turn_done(number, &id).await;
        id
    }

    fn folder(&self, id: &str) -> PathBuf {
        PathBuf::from(self.server.worktree(id).root)
    }

    fn commit(&self, id: &str, files: &[(&str, &str)]) {
        let folder = self.folder(id);
        for (file, text) in files {
            write(folder.join(file), text);
        }
        git(&folder, &["add", "."]);
        git(&folder, &["commit", "-q", "-m", &format!("change {}", files[0].0)]);
    }

    async fn queue(&self, id: &str) {
        self.server.manager.queue_branch(id).await.expect("queued");
    }

    fn hold(&self) {
        write(self.world.base.join("hold"), "");
    }

    fn let_go(&self) {
        std::fs::remove_file(self.world.base.join("hold")).expect("it was held");
    }

    /// The checks started: branch and commit.
    fn checked(&self) -> Vec<(String, String)> {
        let text = std::fs::read_to_string(self.world.base.join("checked")).unwrap_or_default();
        text.lines().filter_map(|line| line.split_once(' ')).map(|(branch, head)| (branch.to_owned(), head.to_owned())).collect()
    }

    async fn checks(&self, count: usize) {
        until("the check", || self.checked().len() == count).await;
    }

    /// The commits of main, oldest first.
    fn main(&self) -> Vec<String> {
        git(&self.repo, &["log", "--reverse", "--format=%s", "main"]).lines().map(str::to_owned).collect()
    }

    async fn stage(&self, id: &str, stage: &str) {
        until(stage, || self.server.merge_card(id)["stage"] == stage).await;
    }

    async fn out(&self, id: &str) {
        until("out of the queue", || self.server.worktree(id).merge.is_none()).await;
    }

    fn sent(&self, number: usize) -> Vec<String> {
        self.server.process(number).sent()
    }

    async fn asked(&self, number: usize, messages: usize) {
        until("the instruction", || self.sent(number).len() == messages).await;
    }
}

async fn a_while() {
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[tokio::test]
async fn five_sessions_land_in_order_and_only_the_two_that_fail_are_woken() {
    local(async {
        let project = project().await;
        let first = project.done("Ada", 0, &[("app.ts", "export const a = 2;\n")]).await;
        let clash = project.done("Bob", 1, &[("app.ts", "export const a = 3;\n")]).await;
        let red = project.done("Cleo", 2, &[("red.txt", "no\n"), ("red.ts", "red\n")]).await;
        let fourth = project.done("Dan", 3, &[("four.ts", "4\n")]).await;
        let fifth = project.done("Eve", 4, &[("five.ts", "5\n")]).await;
        project.hold();
        for id in [&first, &clash, &red, &fourth, &fifth] {
            project.queue(id).await;
        }
        project.checks(1).await;
        project.let_go();
        project.server.merged(&first).await;
        project.server.merged(&fourth).await;
        project.server.merged(&fifth).await;
        project.stage(&clash, "fixing").await;
        project.stage(&red, "fixing").await;
        assert_eq!(project.main(), ["init", "change app.ts", "change four.ts", "change five.ts"]);
        // the three good ones were told nothing after their first message
        for number in [0, 3, 4] {
            assert_eq!(project.sent(number).len(), 1, "{:?}", project.sent(number));
        }
        // each check ran on a commit holding all that had landed before it
        let checked = project.checked();
        for (branch, head) in &checked {
            let landed = git(&project.repo, &["log", "--format=%H", head]);
            let before = git(&project.repo, &["log", "--format=%H", "main", "--grep", "change app.ts"]);
            assert!(branch.contains("ada") || landed.contains(before.lines().next().expect("a commit")), "{branch} {head}");
        }
        let told = project.server.process(1).last_sent();
        assert!(told.contains("app.ts") && told.contains("<files-in-conflict-") && told.contains("git rebase main"), "{told}");
        let told = project.server.process(2).last_sent();
        assert!(told.contains("boom: red.txt is there") && told.contains("<check-output-"), "{told}");
        assert!(project.server.events(&clash).iter().any(|ev| ev["k"] == "start" && ev["text"] == (st().worktree.queue_bubble)("main").as_str()));

        // both fixed: they land in the order their fixes ended
        let folder = project.folder(&red);
        git(&folder, &["rm", "-q", "red.txt"]);
        git(&folder, &["commit", "-q", "--amend", "--no-edit"]);
        project.server.turn(2, &red);
        project.server.merged(&red).await;
        let folder = project.folder(&clash);
        git(&folder, &["reset", "-q", "--hard", "main"]);
        project.commit(&clash, &[("app.ts", "export const a = 23;\n")]);
        project.server.turn(1, &clash);
        project.server.merged(&clash).await;
        assert_eq!(project.main(), ["init", "change app.ts", "change four.ts", "change five.ts", "change red.txt", "change app.ts"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn pressed_while_the_agent_works_it_lands_after_the_turn() {
    local(async {
        let project = project().await;
        let id = project.session("Ada", 0).await;
        project.commit(&id, &[("one.ts", "1\n")]);
        project.queue(&id).await;
        a_while().await;
        assert_eq!((project.server.merge_card(&id)["stage"].clone(), project.checked().len()), (json!("waiting"), 0));
        project.server.turn(0, &id);
        project.server.merged(&id).await;
        assert!(project.server.branch_news(&id, "merged"));
        assert_eq!(project.main(), ["init", "change one.ts"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn one_that_changed_nothing_leaves_the_queue_without_a_merge() {
    local(async {
        let project = project().await;
        let id = project.session("Ada", 0).await;
        project.queue(&id).await;
        project.server.turn(0, &id);
        project.out(&id).await;
        assert!(project.server.noted(&id, st().worktree.nothing_to_merge));
        assert!(!project.server.branch_news(&id, "merged"));
        // at rest with nothing to merge, it is refused
        assert_eq!(project.server.manager.queue_branch(&id).await, Err(st().worktree.nothing_to_merge.to_owned()));
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_background_task_left_running_is_waited_for() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let background = |tasks: Value| project.server.process(0).emit(json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": tasks }));
        background(json!([{ "task_id": "w1", "task_type": "local_workflow", "description": "Checks" }]));
        project.queue(&id).await;
        a_while().await;
        assert_eq!(project.checked().len(), 0);
        background(json!([]));
        project.server.merged(&id).await;
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn work_not_in_one_commit_is_first_asked_of_the_session_then_counts_as_a_return() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        write(project.folder(&id).join("two.ts"), "2\n");
        project.queue(&id).await;
        project.asked(0, 2).await;
        assert!(project.server.process(0).last_sent().contains("git rebase main"));
        assert_eq!(project.server.merge_card(&id)["stage"], "preparing");
        // the turn ends and the file is still not committed: asked again, and counted
        project.server.turn(0, &id);
        project.asked(0, 3).await;
        assert_eq!(project.server.merge_card(&id)["returns"], 1);
        let folder = project.folder(&id);
        git(&folder, &["add", "."]);
        git(&folder, &["reset", "-q", "--soft", "main"]);
        git(&folder, &["commit", "-q", "-m", "both"]);
        project.server.turn(0, &id);
        project.server.merged(&id).await;
        assert_eq!(project.main(), ["init", "both"]);
        assert_eq!(project.sent(0).len(), 3);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_base_moved_by_hand_during_the_check_is_checked_again() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.hold();
        project.queue(&id).await;
        project.checks(1).await;
        commit(&project.repo, "other.ts", "by hand\n");
        project.let_go();
        project.server.merged(&id).await;
        let checked = project.checked();
        assert_eq!(checked.len(), 2);
        assert_eq!(checked[1].1, git(&project.repo, &["rev-parse", "main"]));
        assert_eq!(project.main(), ["init", "change other.ts", "change one.ts"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_branch_moved_by_hand_during_the_check_is_not_landed_unchecked() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.hold();
        project.queue(&id).await;
        project.checks(1).await;
        let folder = project.folder(&id);
        write(folder.join("one.ts"), "changed by hand\n");
        git(&folder, &["commit", "-q", "-a", "--amend", "--no-edit"]);
        project.let_go();
        project.server.merged(&id).await;
        let checked = project.checked();
        assert_eq!(checked.len(), 2);
        assert_eq!(checked[1].1, git(&project.repo, &["rev-parse", "main"]));
        assert_eq!(read(project.repo.join("one.ts")), "changed by hand\n");
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_check_that_leaves_files_behind_sends_the_branch_back() {
    local(async {
        let mut project = project().await;
        project.check_is("echo built > built.txt", None);
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.queue(&id).await;
        project.asked(0, 2).await;
        assert!(project.server.process(0).last_sent().contains("git status"));
        assert_eq!((project.server.merge_card(&id)["stage"].clone(), project.server.merge_card(&id)["returns"].clone()), (json!("fixing"), json!(1)));
        assert_eq!(project.main(), ["init"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn red_three_times_it_stops_and_the_user_is_told() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("red.txt", "no\n")]).await;
        project.queue(&id).await;
        project.asked(0, 2).await;
        assert_eq!(project.server.merge_card(&id)["why"], "red");
        project.server.turn(0, &id);
        project.asked(0, 3).await;
        assert_eq!(project.server.merge_card(&id)["returns"], 2);
        project.server.turn(0, &id);
        let card = project.server.failed(&id).await;
        assert_eq!((card["queued"].clone(), card["problem"]["kind"].clone(), card["problem"]["code"].clone()), (json!(true), json!("red"), json!(1)));
        assert!(card["problem"]["output"].as_str().expect("its output").contains("boom"));
        assert_eq!(project.sent(0).len(), 3);
        assert!(project.server.deps.attentions.borrow().contains(&AttentionKind::Error));
        assert!(project.server.noted(&id, "boom"));
        // Try again puts it back in the queue
        project.queue(&id).await;
        project.asked(0, 4).await;
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn without_a_check_command_it_is_refused() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        assert_eq!(project.server.worktree(&id).can_check, Some(true));
        project.check_is("  ", None);
        assert_eq!(project.server.manager.queue_branch(&id).await, Err(st().worktree.no_check.to_owned()));
        assert!(project.server.worktree(&id).merge.is_none());
        project.server.manager.refresh_branch(&id).await;
        assert_eq!(project.server.worktree(&id).can_check, None);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_command_that_cannot_start_or_passes_its_limit_is_told_to_the_user_not_the_agent() {
    local(async {
        let mut project = project().await;
        let missing = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.check_is("no-such-command-here", None);
        project.queue(&missing).await;
        let card = project.server.failed(&missing).await;
        assert_eq!((card["problem"]["kind"].clone(), card["problem"]["code"].clone()), (json!("noStart"), json!(127)));
        let slow = project.done("Bob", 1, &[("two.ts", "2\n")]).await;
        project.check_is("echo started; sleep 30", Some(0.005));
        project.queue(&slow).await;
        let card = project.server.failed(&slow).await;
        assert_eq!((card["problem"]["kind"].clone(), card["queued"].clone()), (json!("timedOut"), json!(true)));
        assert!(card["problem"]["output"].as_str().expect("its output").contains("started"));
        assert_eq!((project.sent(0).len(), project.sent(1).len()), (1, 1));
        assert_eq!(project.main(), ["init"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_message_sent_during_the_check_reaches_the_agent_and_the_check_runs_again() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.hold();
        project.queue(&id).await;
        project.checks(1).await;
        project.server.send(&id, "one more thing");
        assert!(project.server.process(0).last_sent().contains("one more thing"));
        project.stage(&id, "waiting").await;
        project.let_go();
        a_while().await;
        assert_eq!(project.main(), ["init"]);
        project.server.turn(0, &id);
        project.server.merged(&id).await;
        assert_eq!(project.checked().len(), 2);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn leaving_the_queue_keeps_the_branch_and_lets_the_next_one_start() {
    local(async {
        let project = project().await;
        // while it waits for its turn to end
        let working = project.session("Ada", 0).await;
        project.commit(&working, &[("one.ts", "1\n")]);
        project.queue(&working).await;
        project.server.manager.leave_queue(&working).expect("left");
        project.server.turn_done(0, &working).await;
        assert!(project.server.worktree(&working).merge.is_none());
        assert_eq!(project.checked().len(), 0);
        // during its check: the check stops and the next one starts
        let next = project.done("Bob", 1, &[("two.ts", "2\n")]).await;
        project.hold();
        project.queue(&working).await;
        project.checks(1).await;
        project.queue(&next).await;
        project.server.manager.leave_queue(&working).expect("left");
        project.checks(2).await;
        project.let_go();
        project.server.merged(&next).await;
        assert!(project.server.worktree(&working).merge.is_none());
        assert_eq!(project.main(), ["init", "change two.ts"]);
        // while the session prepares its commit
        write(project.folder(&working).join("draft.ts"), "draft\n");
        project.queue(&working).await;
        project.asked(0, 2).await;
        project.server.manager.leave_queue(&working).expect("left");
        project.server.turn_done(0, &working).await;
        assert!(project.server.worktree(&working).merge.is_none());
        assert_eq!(project.sent(0).len(), 2);
        assert_eq!(read(project.folder(&working).join("draft.ts")), "draft\n");
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_queued_session_is_not_merged_thrown_away_or_asked_for_a_pull_request_meanwhile() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.hold();
        project.queue(&id).await;
        project.checks(1).await;
        let refused = Err((st().worktree.queued)("Ada"));
        assert_eq!(project.server.manager.merge_branch(&id, false).await, refused);
        assert_eq!(project.server.manager.pull_request(&id), refused);
        assert_eq!(project.server.manager.discard_branch(&id).await, refused);
        assert_eq!(project.server.manager.queue_branch(&id).await, Err((st().worktree.queue_merging)("Ada")));
        project.let_go();
        project.server.merged(&id).await;
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_session_switched_off_during_its_check_frees_the_queue() {
    local(async {
        let project = project().await;
        let off = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let next = project.done("Bob", 1, &[("two.ts", "2\n")]).await;
        project.hold();
        project.queue(&off).await;
        project.queue(&next).await;
        project.checks(1).await;
        project.server.manager.forget(&off, None).await.expect("switched off");
        project.checks(2).await;
        project.let_go();
        project.server.merged(&next).await;
        assert_eq!(project.main(), ["init", "change two.ts"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn an_interrupted_turn_leaves_the_queue_and_a_failed_one_stops_there() {
    local(async {
        let project = project().await;
        let id = project.session("Ada", 0).await;
        project.commit(&id, &[("one.ts", "1\n")]);
        project.queue(&id).await;
        project.server.process(0).emit(init(&id));
        project.server.manager.interrupt(&id).expect("interrupted");
        project.server.turn_done(0, &id).await;
        assert!(project.server.worktree(&id).merge.is_none());
        project.server.send(&id, "go on");
        project.queue(&id).await;
        project.server.failed_turn(0, &id);
        assert_eq!(project.server.failed(&id).await, json!({ "step": "failed", "problem": { "kind": "stopped" }, "queued": true }));
        assert_eq!(project.main(), ["init"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn closed_while_it_works_it_leaves_the_queue() {
    local(async {
        let project = project().await;
        let id = project.session("Ada", 0).await;
        project.commit(&id, &[("one.ts", "1\n")]);
        project.queue(&id).await;
        project.server.manager.close(&id).await.expect("closed");
        a_while().await;
        assert!(project.server.worktree(&id).merge.is_none());
        assert_eq!(project.main(), ["init"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_message_waiting_goes_before_the_fix_and_no_return_is_counted() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("app.ts", "export const a = 2;\n")]).await;
        commit(&project.repo, "app.ts", "export const a = 3;\n");
        // sent while the rebase holds the session: it leaves first
        project.queue(&id).await;
        until("the rebase", || project.server.manager.list().iter().any(|_| project.server.merge_card(&id)["stage"] == "rebasing")).await;
        project.server.send(&id, "wait, one thing");
        project.asked(0, 2).await;
        assert!(project.server.process(0).last_sent().contains("wait, one thing"));
        project.stage(&id, "waiting").await;
        assert!(project.server.merge_card(&id).get("returns").is_none());
        project.server.turn(0, &id);
        project.asked(0, 3).await;
        assert_eq!(project.server.merge_card(&id)["returns"], 1);
        assert_eq!(project.server.merge_card(&id)["why"], "conflict");
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn an_untrusted_session_or_a_forks_branch_never_runs_its_code() {
    local(async {
        let project = project().await;
        let fork = project.done("Bob", 0, &[("two.ts", "2\n")]).await;
        let branch = project.server.worktree(&fork).branch;
        set_branch_note(&project.repo, &branch, &BranchNote { fork: Some("someone".to_owned()), ..BranchNote::default() }).await.expect("noted");
        assert_eq!(project.server.manager.queue_branch(&fork).await, Err(st().worktree.queue_fork.to_owned()));
        // a folder running code of its own, opened without it
        commit(&project.repo, ".mcp.json", &json!({ "mcpServers": { "tools": { "command": "node" } } }).to_string());
        let id = project.server.create(json!({ "cwd": project.repo, "name": "Ada", "text": "go", "isolate": {}, "trust": "restricted" })).await.id;
        project.server.ready(&id, 2).await;
        project.commit(&id, &[("one.ts", "1\n")]);
        project.server.turn_done(1, &id).await;
        assert_eq!(project.server.manager.queue_branch(&id).await, Err(st().worktree.queue_untrusted.to_owned()));
        assert_eq!(project.checked().len(), 0);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn stopped_during_a_check_it_goes_on_with_it_at_the_next_start() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.hold();
        project.queue(&id).await;
        project.checks(1).await;
        let at = project.server.merge_card(&id)["at"].clone();
        project.server.stop().await;
        project.let_go();
        assert_eq!(project.main(), ["init"]);
        project.again().await;
        assert_eq!(project.server.merge_card(&id)["at"], at);
        project.server.merged(&id).await;
        assert_eq!((project.checked().len(), project.main()), (2, vec!["init".to_owned(), "change one.ts".to_owned()]));
        project.server.stop().await;
    })
    .await;
}

/// The saved list with this stage for its one session, as a stop in the middle of that step leaves it.
fn save_stage(project: &Project, stage: &str) {
    let file = project.world.base.join("data/sessions.json");
    let mut saved: Value = serde_json::from_str(&read(&file)).expect("the list");
    saved["sessions"][0]["worktree"]["merge"] = json!({ "step": "queued", "stage": stage, "at": 5, "returns": 1 });
    write(&file, &saved.to_string());
}

#[tokio::test]
async fn a_rebase_cut_by_a_stop_is_put_back_before_the_queue_goes_on() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("app.ts", "export const a = 2;\n")]).await;
        let folder = project.folder(&id);
        let head = git(&folder, &["rev-parse", "HEAD"]);
        commit(&project.repo, "app.ts", "export const a = 3;\n");
        project.server.stop().await;
        let rebase = Command::new("git").args(["rebase", "main"]).current_dir(&folder).output().expect("git runs");
        assert!(!rebase.status.success(), "it stops on the conflict");
        save_stage(&project, "rebasing");
        project.again().await;
        project.stage(&id, "fixing").await;
        assert_eq!(git(&folder, &["status", "--porcelain"]), "");
        assert_eq!((git(&folder, &["rev-parse", "HEAD"]), git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"])), (head, "os/work-ada".to_owned()));
        assert_eq!((project.server.merge_card(&id)["returns"].clone(), project.server.merge_card(&id)["why"].clone()), (json!(2), json!("conflict")));
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_landing_cut_by_a_stop_is_finished_at_the_next_start() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let (folder, branch) = (project.folder(&id), project.server.worktree(&id).branch);
        project.server.stop().await;
        // the base had moved, the session had not left its folder yet
        git(&project.repo, &["merge", "-q", "--ff-only", &branch]);
        save_stage(&project, "landing");
        project.again().await;
        project.server.merged(&id).await;
        assert!(project.server.branch_news(&id, "merged"));
        assert!(!exists(folder));
        assert_eq!(project.checked().len(), 0);
        assert_eq!(project.main(), ["init", "change one.ts"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_landing_cut_before_the_base_moved_is_checked_and_landed() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.server.stop().await;
        save_stage(&project, "landing");
        project.again().await;
        project.server.merged(&id).await;
        assert_eq!((project.checked().len(), project.main()), (1, vec!["init".to_owned(), "change one.ts".to_owned()]));
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn cut_while_working_it_says_it_stopped_and_stays_out_of_main() {
    local(async {
        let mut project = project().await;
        let id = project.session("Ada", 0).await;
        project.commit(&id, &[("one.ts", "1\n")]);
        project.server.process(0).emit(init(&id));
        project.queue(&id).await;
        project.server.stop().await;
        project.again().await;
        assert_eq!(project.server.failed(&id).await, json!({ "step": "failed", "problem": { "kind": "stopped" }, "queued": true }));
        assert_eq!(project.main(), ["init"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn compacted_while_it_waits_it_still_gets_its_turn() {
    local(async {
        let project = project().await;
        let waiting = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let first = project.done("Bob", 1, &[("two.ts", "2\n")]).await;
        project.hold();
        project.queue(&first).await;
        project.checks(1).await;
        project.queue(&waiting).await;
        assert!(project.server.manager.session(&waiting).expect("there").auto_compact("/compact").expect("started"));
        project.let_go();
        project.server.merged(&first).await;
        a_while().await;
        assert_eq!(project.main(), ["init", "change two.ts"]);
        // a compaction ends with no turn of the session's own
        project.server.process(0).emit(result("compacted"));
        project.server.merged(&waiting).await;
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_check_the_repository_shares_runs_only_in_a_trusted_folder() {
    local(async {
        let mut project = project().await;
        // no command of the user's own: only what the repository's file says
        project.server.deps.choices.borrow_mut().scripts = Default::default();
        project.check = (String::new(), None);
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let ran = project.world.base.join("ran");
        commit(&project.repo, "snowkite.json", &json!({ "check": format!("touch '{}'", ran.display()) }).to_string());
        assert_eq!(project.server.manager.queue_branch(&id).await, Err(st().worktree.no_check.to_owned()));
        project.server.manager.refresh_branch(&id).await;
        assert_eq!(project.server.worktree(&id).can_check, None);
        // and a new session there is asked about the folder first
        let asked = project.server.manager.create(serde_json::from_value(json!({ "cwd": project.repo, "name": "Bob", "text": "go" })).expect("options"), Started::default()).await;
        assert!(asked.is_err_and(|refused| format!("{refused:?}").contains("snowkite.json check")));
        assert!(!exists(ran));
        project.server.stop().await;
    })
    .await;
}

/// A check that commits when `file` is there, each time something else.
fn committing_check(project: &Project, file: &str, how: &str) -> String {
    let base = project.world.base.display();
    format!("if [ -f {file} ]; then echo x >> '{base}/runs'; git commit -q {how} --allow-empty -m \"run $(wc -l < '{base}/runs')\"; fi")
}

#[tokio::test]
async fn a_check_that_rewrites_the_commit_is_given_up_and_the_queue_goes_on() {
    local(async {
        let mut project = project().await;
        let amending = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let next = project.done("Bob", 1, &[("two.ts", "2\n")]).await;
        project.check_is(&committing_check(&project, "one.ts", "--amend"), None);
        project.queue(&amending).await;
        project.queue(&next).await;
        let card = project.server.failed(&amending).await;
        assert_eq!((card["queued"].clone(), card["problem"].clone()), (json!(true), json!({ "kind": "git", "text": st().worktree.queue_moving })));
        assert_eq!(read(project.world.base.join("runs")).lines().count(), 3);
        assert!(project.server.deps.attentions.borrow().contains(&AttentionKind::Error));
        project.server.merged(&next).await;
        assert_eq!(project.main(), ["init", "change two.ts"]);
        assert_eq!(project.sent(0).len(), 1);
        // pressed again, it has its three tries again
        project.queue(&amending).await;
        project.server.failed(&amending).await;
        until("three more", || read(project.world.base.join("runs")).lines().count() == 6).await;
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_check_that_adds_a_commit_does_not_wake_its_session_for_ever() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.check_is(&committing_check(&project, "one.ts", ""), None);
        project.queue(&id).await;
        let folder = project.folder(&id);
        // the session squashes each time it is asked
        for messages in [2, 3] {
            project.asked(0, messages).await;
            git(&folder, &["reset", "-q", "--soft", "main"]);
            git(&folder, &["commit", "-q", "-m", "one"]);
            project.server.turn(0, &id);
        }
        let card = project.server.failed(&id).await;
        assert_eq!(card["problem"]["text"], st().worktree.queue_moving);
        assert_eq!(project.sent(0).len(), 3);
        assert_eq!(project.main(), ["init"]);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_base_that_moves_during_every_check_is_checked_again_not_given_up() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let (command, repo, base) = (project.check.0.clone(), project.repo.display().to_string(), project.world.base.display().to_string());
        let moving = format!("{command}; n=$(wc -l < '{base}/checked'); if [ $n -le 4 ]; then git -C '{repo}' commit -q --allow-empty -m \"hand $((n))\"; fi");
        project.check_is(&moving, None);
        project.queue(&id).await;
        project.server.merged(&id).await;
        assert_eq!((project.checked().len(), project.main().last().cloned()), (5, Some("change one.ts".to_owned())));
        // rebased by the queue itself: the thread does not say the session will do it
        assert!(!project.server.branch_news(&id, "moved"));
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn joining_and_leaving_are_saved_at_once() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let saved = || {
            let text = read(project.world.base.join("data/sessions.json"));
            serde_json::from_str::<Value>(&text).expect("the list")["sessions"][0]["worktree"]["merge"]["step"].clone()
        };
        project.hold();
        project.queue(&id).await;
        assert_eq!(saved(), "queued");
        project.server.manager.leave_queue(&id).expect("left");
        assert_eq!(saved(), Value::Null);
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn cleaning_branches_leaves_a_queued_one_alone() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        project.hold();
        project.queue(&id).await;
        project.checks(1).await;
        let (folder, branch) = (project.folder(&id), project.server.worktree(&id).branch);
        let (_, rows) = project.server.manager.branches(&project.repo.display().to_string()).await.expect("rows");
        let row = rows.into_iter().find(|row| row.branch == branch).expect("its row");
        let chosen = CleanedBranch { branch: branch.clone(), folder: row.folder, head: row.head, dirty: row.dirty, local_files: row.local_files, unread: row.unread };
        let failed = project.server.manager.clean_branches(&project.repo.display().to_string(), &[chosen]).await.expect("asked");
        assert_eq!(failed, [branch]);
        assert!(exists(folder));
        project.let_go();
        project.server.merged(&id).await;
        project.server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_check_command_removed_is_told_to_the_sessions_at_once() {
    local(async {
        let mut project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        assert_eq!(project.server.worktree(&id).can_check, Some(true));
        project.check_is("", None);
        project.server.manager.scripts_changed();
        assert_eq!(project.server.worktree(&id).can_check, None);
        project.server.stop().await;
    })
    .await;
}

/// A server killed alone leaves its rebase under way; Try again puts it back and queues the branch.
#[tokio::test]
async fn try_again_puts_back_the_rebase_a_killed_server_left() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        let folder = project.folder(&id);
        commit(&project.repo, "other.ts", "by hand\n");
        let head = git(&folder, &["rev-parse", "HEAD"]);
        let marker = git(&folder, &["rev-parse", "--path-format=absolute", "--git-path", "snowkite-rebase"]);
        write(&marker, &head);
        let cut = Command::new("git").args(["rebase", "--exec", "false", "main"]).current_dir(&folder).output().expect("git runs");
        assert!(!cut.status.success());
        git(&folder, &["reset", "-q", "--hard", "main"]);
        project.queue(&id).await;
        project.server.merged(&id).await;
        assert_eq!(project.main(), ["init", "change other.ts", "change one.ts"]);
        project.server.stop().await;
    })
    .await;
}

/// The rebase of a branch that was left goes on to its end: a new press must not take it for one a killed server left.
#[cfg(unix)]
#[tokio::test]
async fn pressed_again_while_the_rebase_of_a_left_place_runs_it_is_not_cut() {
    local(async {
        let project = project().await;
        let id = project.done("Ada", 0, &[("one.ts", "1\n")]).await;
        commit(&project.repo, "other.ts", "by hand\n");
        // the rebase stays in its checkout while `hold` is there
        let base = project.world.base.display().to_string();
        write(project.repo.join(".git/info/attributes"), "other.ts filter=slow\n");
        git(&project.repo, &["config", "filter.slow.smudge", &format!("touch '{base}/smudging'; while [ -f '{base}/hold' ]; do sleep 0.02; done; cat")]);
        git(&project.repo, &["config", "filter.slow.clean", "cat"]);
        project.hold();
        project.queue(&id).await;
        until("the rebase", || project.world.base.join("smudging").exists()).await;
        project.server.manager.leave_queue(&id).expect("left");
        project.queue(&id).await;
        project.let_go();
        project.server.merged(&id).await;
        assert_eq!(project.main(), ["init", "change other.ts", "change one.ts"]);
        project.server.stop().await;
    })
    .await;
}
