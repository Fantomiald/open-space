//! The tools about sessions, settings, lists, mods, pull requests and external agents. Who is given
//! which tool is the server's to decide (mcp/server), as in the old one.

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::automation::triggers::{CONNECT_TOOL, KEEP_SIGNED_IN, SWITCH_BROWSER, USE_MAC_APPS};
use shared::types::{ListSection, ListSections, SessionInfo};

use crate::automation::watch::session_agent::from_automation;
use crate::base::json::{Json, as_string};
use crate::base::text::trim;
use crate::i18n::st;
use crate::mcp::server::{Caller, ToolCall, ToolGroup, ToolResult, calling_session, failure};

mod back;
mod create;
mod live;
mod look;
mod memory;
mod mods;
mod rules;
mod sections;
mod settings;
mod work;

#[cfg(test)]
mod tests;

/// The tools of this folder.
pub struct SessionTools;

impl ToolGroup for SessionTools {
    fn call<'a>(&'a self, call: ToolCall<'a>) -> Option<LocalBoxFuture<'a, ToolResult>> {
        Some(match call.name {
            "list_sessions" => live::list(call).boxed_local(),
            "send_message" => live::send(call).boxed_local(),
            "answer_permission" => live::answer(call).boxed_local(),
            "stop_session" => live::stop(call).boxed_local(),
            "rest_session" => live::rest(call).boxed_local(),
            "set_remote" => live::remote(call).boxed_local(),
            "tag_session" => live::tag(call).boxed_local(),
            "rename_tag" => live::rename_tag(call).boxed_local(),
            "tune_session" => live::tune(call).boxed_local(),
            "duplicate_session" => live::duplicate(call).boxed_local(),
            "rename_session" => live::rename(call).boxed_local(),
            "set_pending" => live::set_pending(call).boxed_local(),
            "finish_run" => live::finish(call).boxed_local(),
            "pin_session" => sections::pin(call).boxed_local(),
            "manage_section" => sections::manage(call).boxed_local(),
            "move_to_section" => sections::move_to(call).boxed_local(),
            "list_section" => sections::list(call).boxed_local(),
            "create_session" => create::create(call).boxed_local(),
            "list_accounts" => create::accounts(call).boxed_local(),
            "switch_account" => create::switch_account(call).boxed_local(),
            "delegate" => work::delegate(call).boxed_local(),
            "generate_image" => work::generate_image(call).boxed_local(),
            "list_workers" => work::list_workers(call).boxed_local(),
            "stop_worker" => work::stop_worker(call).boxed_local(),
            "link_pull_request" => work::link(call).boxed_local(),
            "watch_pull_request" => work::watch(call).boxed_local(),
            "unwatch_pull_request" => work::unwatch(call).boxed_local(),
            "send_file" => work::send_file(call).boxed_local(),
            SWITCH_BROWSER => settings::switch_browser(call).boxed_local(),
            KEEP_SIGNED_IN => settings::keep_signed_in(call).boxed_local(),
            "get_settings" => settings::get(call).boxed_local(),
            "update_settings" => settings::update(call).boxed_local(),
            "save_style" => look::save_style(call).boxed_local(),
            "delete_style" => look::delete_style(call).boxed_local(),
            "add_wallpaper" => look::add_wallpaper(call).boxed_local(),
            "delete_wallpaper" => look::delete_wallpaper(call).boxed_local(),
            "list_mods" => mods::list(call).boxed_local(),
            "create_mod" => mods::create(call).boxed_local(),
            "configure_mod" => mods::configure(call).boxed_local(),
            "update_mod" => mods::update(call).boxed_local(),
            "delete_mod" => mods::delete(call).boxed_local(),
            "list_dashboards" => mods::dashboards(call).boxed_local(),
            "save_dashboard" => mods::save_dashboard(call).boxed_local(),
            "delete_dashboard" => mods::delete_dashboard(call).boxed_local(),
            "list_tag_rules" => rules::list(call).boxed_local(),
            "save_tag_rule" => rules::save(call).boxed_local(),
            "delete_tag_rule" => rules::delete(call).boxed_local(),
            "move_tag_rule" => rules::move_rule(call).boxed_local(),
            "set_status_rules" => rules::status(call).boxed_local(),
            "read_memory" => memory::read(call).boxed_local(),
            "save_memory" => memory::save(call).boxed_local(),
            "session_messages" => back::messages(call).boxed_local(),
            "fork_session" => back::fork(call).boxed_local(),
            "rewind_session" => back::rewind(call).boxed_local(),
            "retry_session" => back::retry(call).boxed_local(),
            "mark_unread" => back::unread(call).boxed_local(),
            "list_machines" => back::machines(call).boxed_local(),
            "start_on_machine" => back::start_on_machine(call).boxed_local(),
            USE_MAC_APPS => settings::use_mac_apps(call).boxed_local(),
            CONNECT_TOOL => settings::connect_tool(call).boxed_local(),
            "show_result" => work::show_result(call).boxed_local(),
            "pull_request_points" => work::pull_request_points(call).boxed_local(),
            "review_points" => work::review_points(call).boxed_local(),
            "install_mod" => mods::install(call).boxed_local(),
            "read_mod" => mods::read(call).boxed_local(),
            "act_on_mod" => mods::act(call).boxed_local(),
            _ => return None,
        })
    }
}

impl<'a> ToolCall<'a> {
    /// An argument as given, null when left out.
    fn arg(&self, key: &str) -> &'a Value {
        self.args.get(key).unwrap_or(&Value::Null)
    }

    /// An argument that is a text, "" when it is not.
    fn string(&self, key: &str) -> &'a str {
        as_string(self.arg(key), "")
    }

    /// The calling session's id, when the caller is one.
    fn own_id(&self) -> Option<&'a str> {
        match self.caller {
            Caller::Session(id) => Some(id),
            _ => None,
        }
    }

    /// The session named by `sessionId`, else the caller's own, else "".
    fn target_id(&self) -> &'a str {
        Some(self.string("sessionId")).filter(|id| !id.is_empty()).or(self.own_id()).unwrap_or_default()
    }

    fn session_of(&self, id: &str) -> Option<SessionInfo> {
        self.api.sessions().into_iter().find(|session| session.id == id)
    }

    /// The session the call acts on; the error says there is none.
    fn session(&self, id: &str) -> Result<SessionInfo, String> {
        self.session_of(id).ok_or_else(|| (st().triggers.mcp.no_session)(id))
    }

    /// The session that calls, as it is listed.
    fn calling(&self) -> Option<SessionInfo> {
        calling_session(self.api, self.caller)
    }

    /// Whether a session calls about a session that is neither itself nor one it started.
    /// Whether the caller is a session that works without the user: an automation's run or a pipeline's agent.
    fn runs_alone(&self) -> bool {
        self.own_id().is_some() && self.calling().is_none_or(|calling| from_automation(Some(&calling)))
    }

    fn of_another(&self, target: &SessionInfo) -> bool {
        self.own_id().is_some_and(|own| target.id != own && target.spawned_by.as_deref() != Some(own))
    }

    fn unknown(&self) -> ToolResult {
        Ok(failure((st().triggers.mcp.unknown_tool)(self.name)))
    }

    /// The user's own sections of the session list.
    fn sections(&self) -> ListSections {
        self.api.settings().list_sections.unwrap_or_else(|| ListSections { sections: Vec::new(), placed: Default::default(), pinned: None })
    }
}

/// The section of that name, case and accents aside; none for "".
fn find_section<'a>(current: &'a ListSections, wanted: &str) -> Option<&'a ListSection> {
    let wanted = Some(shared::lists::tags::fold_tag(wanted)).filter(|wanted| !wanted.is_empty())?;
    current.sections.iter().find(|section| shared::lists::tags::fold_tag(&section.name) == wanted)
}

/// The refusal of a section no one made.
fn no_such_section(current: &ListSections, wanted: &str) -> ToolResult {
    let names: Vec<String> = current.sections.iter().map(|section| section.name.clone()).collect();
    Ok(failure((st().triggers.mcp.no_such_section)(wanted, &names)))
}

/// `value.replace(/\s*,\s*/g, ' ').trim()`: one tag, never a list.
fn one_tag(value: &str) -> String {
    let parts: Vec<&str> = value.split(',').collect();
    let last = parts.len() - 1;
    let spaced: Vec<&str> = parts
        .iter()
        .enumerate()
        .map(|(at, part)| {
            let part = if at > 0 { part.trim_start() } else { part };
            if at < last { part.trim_end() } else { part }
        })
        .collect();
    trim(&spaced.join(" ")).to_owned()
}

/// `value.replace(/\s+/g, ' ').trim()`.
fn squeezed(value: &str) -> String {
    value.split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `{...first, ...then}` of two objects.
fn merged(first: Value, then: &Json) -> Value {
    let mut all = first;
    for (key, value) in then {
        all[key] = value.clone();
    }
    all
}

/// An object without the keys it has no value for, as `JSON.stringify` writes `undefined`.
fn known(entries: Value) -> Value {
    let Value::Object(entries) = entries else { return entries };
    json!(entries.into_iter().filter(|(_, value)| !value.is_null()).collect::<Json>())
}
