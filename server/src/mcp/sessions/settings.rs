//! The settings an agent may read and change, the places, and the browser of the user's accounts.

use serde_json::{Value, json};
use shared::accounts::app::{MAX_MAX_LIVE, MIN_MAX_LIVE};
use shared::accounts::browser::{MAX_KEPT_SITES, kept_site_of};
use shared::lists::rail::{parse_rail_hidden, parse_rail_shortcuts};
use shared::types::{AccountsBrowser, RailPage};

use super::look;
use crate::automation::watch::session_agent::from_automation;
use crate::base::json::{Json, as_array, as_json};
use crate::base::text::trim;
use crate::browser::shared::is_kept;
use crate::i18n::st;
use crate::mcp::server::{BrowserSwitch, MacApps, ToolCall, ToolResult, failure, json_text, mcp_settings, on_agent, places_refusal, text};
use crate::tools::catalog::{CatalogTool, TOOLS};

/// The settings as they are written, those left out not there.
fn written(call: &ToolCall<'_>) -> Value {
    json!(call.api.settings())
}

/// These settings of `all`, those that have a value.
fn picked<'a>(all: &Value, keys: impl Iterator<Item = &'a String>) -> Json {
    keys.filter_map(|key| Some((key.clone(), all.get(key)?.clone()))).collect()
}

pub(super) async fn get(call: ToolCall<'_>) -> ToolResult {
    let mut shown = picked(&written(&call), mcp_settings().iter());
    shown.extend(look::shown(&call.api.settings()));
    shown.insert("places".into(), json!(call.api.places()));
    Ok(json_text(&shown))
}

/// Why maxLive is refused: never rounded nor left aside without a word.
fn max_live_refusal(call: &ToolCall<'_>, value: &Value) -> Option<String> {
    let mcp = &st().triggers.mcp;
    if call.api.places().set_by == "OFFICE_MAX_LIVE" {
        return Some(mcp.max_live_locked.to_owned());
    }
    let within = value.as_f64().is_some_and(|max| max.fract() == 0.0 && (f64::from(MIN_MAX_LIVE)..=f64::from(MAX_MAX_LIVE)).contains(&max));
    (!within).then(|| (mcp.max_live_bounds)(f64::from(MIN_MAX_LIVE), f64::from(MAX_MAX_LIVE)))
}

/// The ids of `railMods` that are no mod's, and the mods there are.
fn unknown_mods(call: &ToolCall<'_>, asked: &Value) -> Option<String> {
    let known: Vec<String> = call.api.mods().into_iter().map(|each| each.id).collect();
    let unknown: Vec<String> = as_array(asked).iter().filter_map(Value::as_str).filter(|id| !known.iter().any(|each| each == id)).map(str::to_owned).collect();
    (!unknown.is_empty()).then(|| (st().triggers.mcp.rail_unknown)(&unknown, &known))
}

fn update_refusal(call: &ToolCall<'_>, asked: &Json) -> Option<String> {
    let mcp = &st().triggers.mcp;
    let refused: Vec<String> = asked.keys().filter(|key| !mcp_settings().contains(key)).map(|key| (mcp.setting_refused)(key)).collect();
    if !refused.is_empty() {
        return Some(refused.join("\n"));
    }
    let calling = call.calling();
    if calling.as_ref().is_some_and(|session| session.trigger.is_some() || session.from_run) && asked.contains_key("automataPaused") {
        return Some(mcp.paused_from_run.to_owned());
    }
    if let Some(max) = asked.get("maxLive")
        && let Some(refusal) = places_refusal(calling.as_ref()).map(str::to_owned).or_else(|| max_live_refusal(call, max))
    {
        return Some(refusal);
    }
    if let Some(refusal) = asked.get("railMods").and_then(|mods| unknown_mods(call, mods)) {
        return Some(refusal);
    }
    rail_refusal(asked).or_else(|| look::refusal(call, asked))
}

/// A rail setting is taken whole or not at all: what would be left out is refused.
fn rail_refusal(asked: &Json) -> Option<String> {
    let mcp = &st().triggers.mcp;
    let whole = |value: &Value, kept: Option<usize>| kept == Some(as_array(value).len());
    if asked.get("railShortcuts").is_some_and(|value| !whole(value, parse_rail_shortcuts(value).map(|kept| kept.len()))) {
        return Some(mcp.bad_shortcuts.to_owned());
    }
    let pages = [RailPage::Swarm, RailPage::Pipelines, RailPage::Automata, RailPage::Tools, RailPage::Mods, RailPage::Dashboards];
    let pages: Vec<String> = pages.iter().map(|page| page.as_str().to_owned()).collect();
    asked.get("railHidden").is_some_and(|value| !whole(value, parse_rail_hidden(value).map(|kept| kept.len()))).then(|| (mcp.bad_rail_hidden)(&pages))
}

pub(super) async fn update(call: ToolCall<'_>) -> ToolResult {
    let asked = as_json(call.arg("settings"));
    if let Some(refusal) = update_refusal(&call, asked) {
        return Ok(failure(refusal));
    }
    let asked = &look::completed(&call.api.settings(), asked.clone());
    call.api.change_settings(asked.clone()).await?;
    let mut shown = picked(&written(&call), asked.keys());
    if asked.contains_key("maxLive") {
        shown.insert("places".into(), json!(call.api.places()));
    }
    Ok(json_text(&shown))
}

pub(super) async fn switch_browser(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id().filter(|_| !on_agent(call.api, call.caller)) else { return call.unknown() };
    // a call made before its schema was loaded comes without arguments (seen with 2.1.325): the user's Chrome, what it is for
    let browser = match call.args.get("browser").map(Value::as_str) {
        None => AccountsBrowser::Chrome,
        Some(asked) => match asked.map(AccountsBrowser::from).filter(|browser| !matches!(browser, AccountsBrowser::Other(_))) {
            Some(browser) => browser,
            None => return Ok(failure(st().triggers.mcp.unknown_browser)),
        },
    };
    Ok(text(match call.api.switch_browser(own, browser)? {
        BrowserSwitch::Same => st().triggers.mcp.same_browser,
        BrowserSwitch::Switching => st().triggers.mcp.switching_browser,
    }))
}

pub(super) async fn keep_signed_in(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    if call.own_id().is_none() || on_agent(call.api, call.caller) {
        return call.unknown();
    }
    let typed = trim(call.string("site"));
    let host = url::Url::parse(typed).ok().map_or_else(|| typed.to_owned(), |url| url.host_str().unwrap_or_default().to_owned());
    let bare = if host.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("www.")) { &host[4..] } else { &host };
    let Some(site) = kept_site_of(bare) else { return Ok(failure(mcp.bad_site)) };
    let kept = call.api.settings().kept_sites;
    if is_kept(&site, &kept) {
        return Ok(text((mcp.site_already_kept)(&site)));
    }
    if kept.len() >= MAX_KEPT_SITES {
        return Ok(failure((mcp.too_many_sites)(MAX_KEPT_SITES as f64)));
    }
    call.api.keep_site(&site).await?;
    Ok(text((mcp.site_kept)(&site)))
}

pub(super) async fn use_mac_apps(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let Some(own) = call.own_id().filter(|_| !on_agent(call.api, call.caller)) else { return call.unknown() };
    Ok(match call.api.turn_on_mac_apps(own).await? {
        MacApps::Unconfirmed => failure(mcp.mac_not_confirmed),
        MacApps::Same => text(mcp.mac_already_on),
        MacApps::Missing(missing) => text((mcp.mac_turning_on)(&missing)),
    })
}

/// The tools connect_tool signs in to: the others are Claude Code's own to connect, or go through a command.
fn connectable() -> Vec<&'static CatalogTool> {
    TOOLS.iter().filter(|tool| tool.url.is_some() && !tool.claude_only).collect()
}

pub(super) async fn connect_tool(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let Some(own) = call.own_id().filter(|_| !on_agent(call.api, call.caller)) else { return call.unknown() };
    if from_automation(call.calling().as_ref()) {
        return Ok(failure(mcp.not_from_automation));
    }
    let asked = call.string("tool");
    let tools = connectable();
    let Some(wanted) = tools.iter().find(|tool| tool.id == asked) else {
        let ids: Vec<String> = tools.iter().map(|tool| tool.id.to_owned()).collect();
        return Ok(failure((mcp.tool_not_offered)(asked, &ids)));
    };
    let connected = call.api.connect_tool(own, wanted.id)?;
    Ok(text(if connected { (mcp.tool_already)(wanted.name) } else { (mcp.tool_opened)(wanted.name) }))
}
