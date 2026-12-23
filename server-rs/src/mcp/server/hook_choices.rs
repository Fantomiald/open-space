//! What a webhook call may pick for the run it starts (server/hook-choices.ts): the model, effort and account of some
//! agents of the trigger's pipeline, read from a `members` list in its JSON body, only when the trigger allows it
//! (TriggerInput.launch_choices). Pure: the caller resolves accounts and checks the names against the pipeline.

use shared::types::{AccountInfo, Effort, LaunchChoice, OrEmpty};

use super::find_account;
use crate::base::json::{self, Value};
use crate::base::text::trim;
use crate::i18n::st;

/// What a webhook call picks for the run of a trigger of the pipeline `team`: nothing unless it starts a pipeline and
/// allows launch choices (`allowed`), else what its body says, checked against the pipeline (`unfit`: why they do not fit
/// it, None when they do). `Err`: why it is refused, and nothing starts.
pub fn hook_choices(
    team: &str,
    allowed: bool,
    body: &str,
    accounts: &[AccountInfo],
    unfit: impl FnOnce(&str, &[LaunchChoice]) -> Option<String>,
) -> Result<Vec<LaunchChoice>, String> {
    if team.is_empty() || !allowed {
        return Ok(Vec::new());
    }
    let choices = parsed_choices(body, accounts)?;
    let reason = if choices.is_empty() { None } else { unfit(team, &choices) };
    reason.map_or(Ok(choices), Err)
}

/// The choices a webhook body holds: none when it is not JSON or an object without `members`; an error when `members` is
/// there but does not fit, or an account is unknown or signed out.
fn parsed_choices(body: &str, accounts: &[AccountInfo]) -> Result<Vec<LaunchChoice>, String> {
    let Some(members) = json::parse(body).and_then(|parsed| parsed.get("members").cloned()) else { return Ok(Vec::new()) };
    let Value::Array(members) = members else { return Err(st().triggers.hook_choices.members.to_owned()) };
    members.iter().enumerate().map(|(index, entry)| choice_of(entry, index, accounts)).collect()
}

/// One entry of `members`: a name and, as text, an optional model, effort and account (which must be known and signed in).
fn choice_of(entry: &Value, index: usize, accounts: &[AccountInfo]) -> Result<LaunchChoice, String> {
    let fields = ["name", "model", "effort", "account"].map(|key| entry.get(key));
    let [name, model, effort, account] = fields.map(|field| field.and_then(Value::as_str));
    let all_text = fields.iter().all(|field| field.is_none_or(Value::is_string));
    let Some(name) = name.filter(|name| all_text && !trim(name).is_empty()) else {
        return Err((st().triggers.hook_choices.choice)((index + 1) as f64));
    };
    let account = match account.filter(|account| !account.is_empty()) {
        Some(account) => Some(find_account(accounts, Some(&account.into()))?.id),
        None => None,
    };
    Ok(LaunchChoice {
        name: name.to_owned(),
        model: model.map(str::to_owned),
        effort: effort.map(|effort| OrEmpty((!effort.is_empty()).then(|| Effort::from(effort)))),
        account: account.map(|id| if id.is_empty() { "main".to_owned() } else { id }),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn accounts() -> Vec<AccountInfo> {
        let list = json!([
            { "id": "", "name": "", "email": "main@example.com", "plan": "max", "loggedIn": true, "quota": null },
            { "id": "work", "name": "Work", "email": "work@example.com", "loggedIn": true, "quota": null },
            { "id": "out", "name": "Out", "loggedIn": false, "quota": null },
        ]);
        serde_json::from_value(list).unwrap()
    }

    /// What the pipeline says of a list of choices: a name it does not have, else nothing.
    fn unfit(_team: &str, choices: &[LaunchChoice]) -> Option<String> {
        let known = choices.iter().all(|choice| ["Nora", "Developer", "Reviewer"].contains(&choice.name.as_str()));
        (!known).then(|| "no such member".to_owned())
    }

    fn picked(team: &str, allowed: bool, body: &str) -> Result<Value, String> {
        hook_choices(team, allowed, body, &accounts(), unfit).map(|choices| json!(choices))
    }

    fn allowed(body: &str) -> Result<Value, String> {
        picked("abcdefgh12", true, body)
    }

    fn body() -> String {
        let members = json!([
            { "name": "Developer", "model": "sonnet", "effort": "xhigh", "account": "work" },
            { "name": "Nora", "account": "main" },
            { "name": "Reviewer", "effort": "low" },
        ]);
        json!({ "task": "Add CSV export", "members": members }).to_string()
    }

    /// reads the members of the body, an account by name, email, id or main
    #[test]
    fn reads_the_members_of_the_body() {
        let expected = json!([
            { "name": "Developer", "model": "sonnet", "effort": "xhigh", "account": "work" },
            { "name": "Nora", "account": "main" },
            { "name": "Reviewer", "effort": "low" },
        ]);
        assert_eq!(allowed(&body()), Ok(expected));
        let by_email = json!({ "members": [{ "name": "Developer", "account": "WORK@example.com" }] });
        assert_eq!(allowed(&by_email.to_string()), Ok(json!([{ "name": "Developer", "account": "work" }])));
    }

    /// reads nothing when the trigger does not allow it, or does not start a pipeline
    #[test]
    fn reads_nothing_when_not_allowed_or_not_a_pipeline() {
        assert_eq!(picked("abcdefgh12", false, &body()), Ok(json!([])));
        assert_eq!(picked("", true, &body()), Ok(json!([])));
    }

    /// leaves a body that holds no members, or is not JSON, as plain data
    #[test]
    fn leaves_a_body_with_no_members_as_plain_data() {
        for plain in [r#"{"issue":"PROJ-1"}"#, "not json", "[1,2]", r#""text""#, ""] {
            assert_eq!(allowed(plain), Ok(json!([])), "{plain}");
        }
        assert_eq!(allowed(r#"{"members":[]}"#), Ok(json!([])));
    }

    /// refuses a name the pipeline does not have
    #[test]
    fn refuses_a_name_the_pipeline_does_not_have() {
        let members = json!({ "members": [{ "name": "Developer" }, { "name": "Ghost", "model": "opus" }] });
        assert_eq!(allowed(&members.to_string()), Err("no such member".to_owned()));
    }

    /// refuses an unknown or signed-out account, naming the accounts there are
    #[test]
    fn refuses_an_unknown_or_signed_out_account() {
        let asked = |account: &str| allowed(&json!({ "members": [{ "name": "Developer", "account": account }] }).to_string()).unwrap_err();
        assert!(asked("out").contains("not signed in"));
        let unknown = asked("nobody");
        assert!(unknown.starts_with("No such account \"nobody\". Accounts: ") && unknown.contains("Work"), "{unknown}");
    }

    /// refuses members that are not a list of named choices with text values
    #[test]
    fn refuses_members_that_are_not_named_choices() {
        let wrong = [
            json!("Developer"),
            json!({ "name": "Developer" }),
            json!(["Developer"]),
            json!([{ "model": "sonnet" }]),
            json!([{ "name": "  " }]),
            json!([{ "name": "Developer", "model": 3 }]),
            json!([{ "name": "Developer", "account": ["work"] }]),
            json!([null]),
            json!(null),
        ];
        for members in wrong {
            assert!(allowed(&json!({ "members": members }).to_string()).is_err(), "{members}");
        }
    }
}
