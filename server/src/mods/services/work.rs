//! What waits for the user on GitHub or GitLab (git/changes/work.rs).

use serde_json::json;
use shared::types::Forge;

use super::{Answered, Deps, ServiceError};

pub const WORK: &str = "work";

pub async fn read(forge: &Forge, deps: &impl Deps) -> Answered {
    let (items, failed) = deps.work(forge).await.ok_or_else(ServiceError::disconnected)?.map_err(ServiceError::failed)?;
    Ok(json!({ "items": items, "failed": failed }))
}
