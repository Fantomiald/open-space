use serde_json::{Value, json};
use shared::types::{GitPending, PullRequestLink};

use super::*;

fn texts(context: &Context) -> Vec<String> {
    context.info().pending.unwrap_or_default().into_iter().map(|item| item.text).collect()
}

fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(|tag| (*tag).to_owned()).collect()
}

/// puts several tags on a session, keeps them across a restart, and removes them all with none
#[tokio::test(start_paused = true)]
async fn puts_several_tags_on_a_session() {
    local(async {
        let first = Context::sent("hi");
        first.session.set_tags(&tags(&["Pro", "PDF"]), false);
        let second = restarted(first).await;
        assert_eq!(second.info().tags, Some(tags(&["Pro", "PDF"])));
        second.session.set_tags(&[], false);
        assert_eq!(second.info().tags, None);
    })
    .await;
}

/// adds the automatic tag after the tags of the rules, and keeps it last
#[tokio::test(start_paused = true)]
async fn keeps_the_automatic_tag_last() {
    local(async {
        let context = Context::new();
        context.session.set_tags(&tags(&["Acme"]), false);
        context.session.add_auto_tag("paywall");
        assert_eq!(context.info().tags, Some(tags(&["Acme", "paywall"])));
        context.session.set_tags(&tags(&["Acme", "paywall", "To MEP"]), false);
        assert_eq!(context.info().tags, Some(tags(&["Acme", "To MEP", "paywall"])));
        context.session.set_tags(&tags(&["Acme"]), false);
        assert_eq!(context.info().auto_tag, None, "taken off: it is not the automatic one any more");
    })
    .await;
}

/// remembers which tags were taken off by hand, forgets one put back, and follows a rename
#[tokio::test(start_paused = true)]
async fn remembers_the_tags_taken_off_by_hand() {
    local(async {
        let context = Context::new();
        let manual = |context: &Context| serde_json::to_value(context.info().manual).unwrap();
        context.session.set_tags(&tags(&["Acme", "In progress"]), false);
        assert_eq!(manual(&context), Value::Null);
        context.session.set_tags(&tags(&["Acme"]), true);
        assert_eq!(manual(&context), json!({ "tags": true, "removed": ["In progress"] }));
        context.session.rename_tag("In progress", "Doing");
        assert_eq!(manual(&context)["removed"], json!(["Doing"]));
        context.session.set_tags(&tags(&["Acme", "doing", "Mine"]), true);
        assert_eq!(manual(&context), json!({ "tags": true, "added": ["Mine"] }));
        context.session.section_by_hand();
        context.session.set_tags(&tags(&["Acme"]), true);
        assert_eq!(manual(&context)["section"], json!(true), "a section put by hand stays so");
    })
    .await;
}

/// A renamed tag is renamed where the session holds it: among its tags, suggested, or put on its own.
#[tokio::test(start_paused = true)]
async fn renames_a_tag_where_it_is_held() {
    local(async {
        let context = Context::new();
        context.session.add_auto_tag("paywall");
        context.session.suggest_tag(Some("Paywall".to_owned()));
        context.session.rename_tag("PAYWALL", "Billing");
        let info = context.info();
        assert_eq!((info.tags, info.suggested_tag.as_deref(), info.auto_tag.as_deref()), (Some(tags(&["Billing"])), Some("Billing"), Some("Billing")));
        let told = context.deps.messages.borrow().len();
        context.session.rename_tag("nothing", "Other");
        assert_eq!(context.deps.messages.borrow().len(), told);
        context.session.set_result("Done", 3.0);
        assert_eq!(serde_json::to_value(context.info().result).unwrap(), json!({ "text": "Done", "turn": 3 }));
    })
    .await;
}

/// keeps the list across a restart, lets the user set a line aside, and empties it with none
#[tokio::test(start_paused = true)]
async fn keeps_the_pending_list_across_a_restart() {
    local(async {
        let first = Context::sent("hi");
        first.session.set_pending(&json!(["Pas poussé", "PR à ouvrir"]));
        let second = restarted(first).await;
        assert_eq!(texts(&second), ["Pas poussé", "PR à ouvrir"]);
        let id = second.info().pending.unwrap()[0].id.clone();
        second.session.dismiss_pending(&id);
        assert_eq!(texts(&second), ["PR à ouvrir"]);
        second.session.set_pending(&json!([]));
        assert_eq!(second.info().pending, None);
    })
    .await;
}

/// never takes back a line the user removed, even after a restart
#[tokio::test(start_paused = true)]
async fn never_takes_back_a_line_the_user_removed() {
    local(async {
        let first = Context::sent("hi");
        first.session.set_pending(&json!(["Clé Stripe à fournir", "PR à ouvrir"]));
        let id = first.info().pending.unwrap()[1].id.clone();
        first.session.dismiss_pending(&id);
        let second = restarted(first).await;
        assert_eq!(second.session.set_pending(&json!(["Clé Stripe à fournir", "PR à ouvrir"])), ["PR à ouvrir"]);
        assert_eq!(texts(&second), ["Clé Stripe à fournir"]);
    })
    .await;
}

/// forgets the list on /clear, with the conversation
#[tokio::test(start_paused = true)]
async fn forgets_the_list_on_clear() {
    local(async {
        let context = Context::sent("hi");
        let turn = |conversation: &str| {
            context.process(0).emit(init(conversation));
            context.process(0).emit(result(""));
        };
        turn("s1");
        wait(50).await;
        context.session.set_pending(&json!(["Pas poussé"]));
        context.send("/clear");
        turn("new-conversation");
        assert_eq!(context.info().pending, None);
    })
    .await;
}

fn link(checked_at: u64, checks: &str) -> PullRequestLink {
    serde_json::from_value(json!({
        "forge": "github", "host": "github.com", "repo": "acme/app", "number": 12, "url": "https://github.com/acme/app/pull/12", "title": "Add login",
        "state": "open", "checks": checks, "review": "none", "watched": true, "checkedAt": checked_at,
    }))
    .unwrap()
}

/// keeps the pull requests it linked across a restart
#[tokio::test(start_paused = true)]
async fn keeps_the_pull_requests_across_a_restart() {
    local(async {
        let first = Context::sent("hi");
        first.session.set_pull_requests(vec![link(5, "pending")]);
        let second = restarted(first).await;
        assert_eq!(second.info().pull_requests, Some(vec![link(5, "pending")]));
    })
    .await;
}

/// What git and the forge say is told only when something shown changed.
#[tokio::test(start_paused = true)]
async fn tells_git_and_the_pull_requests_only_when_they_change() {
    local(async {
        let context = Context::new();
        let told = || context.deps.messages.borrow().len();
        let git: GitPending = serde_json::from_value(json!({ "dirty": 1, "unpushed": 0, "noUpstream": false, "branch": "dev" })).unwrap();
        context.session.set_git(Some(git.clone()));
        let after = told();
        context.session.set_git(Some(git));
        assert_eq!(told(), after);
        context.session.set_git(None);
        assert_eq!((told(), context.info().git), (after + 1, None));
        context.session.set_pull_requests(vec![link(5, "pending")]);
        let after = told();
        context.session.set_pull_requests(vec![link(9, "pending")]);
        assert_eq!(told(), after, "only read again");
        assert_eq!(context.info().pull_requests, Some(vec![link(9, "pending")]), "but kept");
        context.session.set_pull_requests(vec![link(12, "success")]);
        assert_eq!(told(), after + 1);
        context.session.set_pull_requests(Vec::new());
        assert_eq!(context.info().pull_requests, None);
    })
    .await;
}
