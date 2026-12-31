//! The notes the agents of a project share, for a session on another agent than Claude Code, which has tools of its own.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use shared::types::PermissionMode;

use crate::base::text::trim;
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, text};
use crate::sessions::store::shared_memory::{NewNote, NotSaved, read_note, save_note, search_notes};

/// One note by its name, those that speak of something, or their list.
pub(super) async fn read(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let Some(notes) = call.own_id().and_then(|own| call.api.shared_notes(own)) else { return call.unknown() };
    let (name, query) = (trim(call.string("name")), trim(call.string("query")));
    if !query.is_empty() && name.is_empty() {
        let found = search_notes(&notes.folder, query);
        return Ok(if found.is_empty() { text((mcp.no_note_found)(query)) } else { text(found.join("\n")) });
    }
    if name.is_empty() {
        return Ok(text(read_note(&notes.folder, "MEMORY").unwrap_or_else(|| mcp.no_notes.to_owned())));
    }
    Ok(read_note(&notes.folder, name).map_or_else(|| failure((mcp.no_note)(name)), text))
}

/// Takes a note, signed with the agent the session runs on.
pub(super) async fn save(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let Some(notes) = call.own_id().and_then(|own| call.api.shared_notes(own)) else { return call.unknown() };
    let calling = call.calling();
    if calling.as_ref().is_some_and(|session| session.permission_mode == PermissionMode::Plan) {
        return Ok(failure(mcp.planning));
    }
    let agent = calling.and_then(|session| session.provider).unwrap_or_default();
    let day = TimeZone::system().to_datetime(Timestamp::now()).date().to_string();
    let name = trim(call.string("name"));
    let note = NewNote { name, title: call.string("title"), description: call.string("description"), content: call.string("content"), agent: &agent, day: &day };
    Ok(match save_note(&notes.folder, &notes.before, &note, call.arg("replace").as_bool() == Some(true)) {
        Ok(()) => text((mcp.note_saved)(name)),
        Err(NotSaved::Name) => failure(mcp.note_name),
        Err(NotSaved::Empty) => failure(mcp.note_empty),
        Err(NotSaved::TooLong) => failure(mcp.note_too_long),
        Err(NotSaved::Exists) => failure((mcp.note_exists)(name)),
        Err(NotSaved::Disk(why)) => failure(why),
    })
}
