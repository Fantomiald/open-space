//! The name of the account a connection signed in to (server/account-names.ts), asked to the tool itself.

use serde_json::{Value, json};
use shared::accounts::tools::clean_label;
use url::Url;

use super::answers::rows_in;
use crate::base::json::{Json, as_array, as_string};

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn address(row: Option<&Json>) -> Option<Url> {
    Url::parse(row.and_then(|row| row.get("url")).and_then(Value::as_str)?).ok()
}

/// "" when the tool is not one that says, or says nothing to go by. `call`: one of the tool's own.
pub async fn name_of_account<E>(tool: Option<&str>, call: impl AsyncFn(&str, Value) -> Result<Value, E>) -> String {
    let named = |row: &Json, key: &str| row.get(key).and_then(Value::as_str).is_some_and(|value| !value.is_empty());
    let label = match tool {
        Some("atlassian") => call("getAccessibleAtlassianResources", json!({})).await.ok().and_then(|answer| {
            let sites = rows_in(&answer, |row| named(row, "url"));
            let has_jira =
                |site: &&Json| as_array(site.get("products").unwrap_or(&Value::Null)).iter().any(|product| as_string(&product["id"], "").to_lowercase().contains("jira"));
            let host = address(sites.iter().find(has_jira).or_else(|| sites.first()))?.host_str()?.to_owned();
            Some(capital(host.strip_suffix(".atlassian.net").unwrap_or(&host)))
        }),
        Some("linear") => call("list_issues", json!({ "limit": 1 })).await.ok().and_then(|answer| {
            let issues = rows_in(&answer, |row| row.get("url").and_then(Value::as_str).is_some_and(|url| url.starts_with("https://linear.app/")));
            Some(capital(address(issues.first())?.path().split('/').nth(1)?))
        }),
        Some("sentry") => call("find_organizations", json!({})).await.ok().and_then(|answer| {
            let organizations = rows_in(&answer, |row| named(row, "slug"));
            let [only] = organizations.as_slice() else { return None };
            let name = only.get("name").and_then(Value::as_str).filter(|name| !name.is_empty());
            Some(name.map_or_else(|| capital(only.get("slug").and_then(Value::as_str).unwrap_or_default()), str::to_owned))
        }),
        _ => None,
    };
    clean_label(&label.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::{Value, json};

    use super::*;

    async fn named(tool: Option<&str>, answer: Value) -> (String, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let label = name_of_account(tool, async |name, _args| {
            asked.borrow_mut().push(name.to_owned());
            Ok::<_, ()>(answer.clone())
        })
        .await;
        (label, asked.into_inner())
    }

    #[tokio::test]
    async fn names_a_connection_after_the_account_it_signed_in_to() {
        let sites = json!([{ "url": "https://other.atlassian.net" }, { "url": "https://acme.atlassian.net", "products": [{ "id": "jira-software" }] }]);
        assert_eq!(named(Some("atlassian"), json!({ "items": sites })).await, ("Acme".to_owned(), vec!["getAccessibleAtlassianResources".to_owned()]));
        assert_eq!(named(Some("linear"), json!({ "issues": [{ "url": "https://linear.app/acme/issue/A-1" }] })).await.0, "Acme");
        assert_eq!(named(Some("sentry"), json!([{ "slug": "acme" }])).await.0, "Acme");
        assert_eq!(named(Some("sentry"), json!([{ "slug": "acme", "name": "Acme Inc" }])).await.0, "Acme Inc");
        assert_eq!(named(Some("sentry"), json!([{ "slug": "a" }, { "slug": "b" }])).await.0, "", "two to choose from");
        assert_eq!(named(Some("linear"), json!({})).await.0, "");
        assert_eq!(named(Some("notion"), json!({})).await, (String::new(), Vec::new()), "a tool that says no name is not asked");
        assert_eq!(named(None, json!({})).await.1, Vec::<String>::new());
    }
}
