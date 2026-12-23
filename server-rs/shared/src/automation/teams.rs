//! shared/teams.ts: the pipelines.

use crate::accounts::messengers::is_messenger_id;

/// `^[a-z0-9]{8,32}$`, as the ids of the bots.
pub fn is_team_id(id: &str) -> bool {
    is_messenger_id(id)
}
