//! The cases of the page's tests (`src/state/teams.test.ts` and its neighbours), and those of the piece itself.

mod agents;
mod board;
mod edit;
mod live;
mod piece;
mod run_list;
mod runs;
mod templates;
mod triggers;
mod writer;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::protocol::{TeamInput, TeamMember};

fn read<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("made up data of the right shape")
}

fn member(id: &str, after: &[&str]) -> TeamMember {
    read(json!({ "id": id, "name": id, "after": after }))
}

fn team(members: Vec<TeamMember>) -> TeamInput {
    TeamInput { name: "T".into(), cwd: "/tmp".into(), lead: read(json!({ "name": "Bob" })), members, ..super::edit::new_team_input("", "auto".into()) }
}

/// `value` with what `more` says instead.
fn with(mut value: Value, more: Value) -> Value {
    for (key, each) in more.as_object().expect("an object") {
        value[key] = each.clone();
    }
    value
}
