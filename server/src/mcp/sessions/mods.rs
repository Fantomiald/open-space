//! Mods and their dashboards.

use serde_json::{Value, json};
use shared::accounts::app::KEPT_PLACES;
use shared::accounts::mods::{MAX_MOD_NAME, MAX_MOD_REQUEST, MOD_ICONS, MOD_REFRESH};
use shared::automation::triggers::is_trigger_id;
use shared::lists::dashboard_grid::{arrange_tiles, tile_size_of};
use shared::lists::dashboards::{MAX_DASHBOARD_NAME, MAX_DASHBOARDS};
use shared::types::{AskedTile, Dashboard, ModEnvValue, ModIcon, ModInfo, ModSettings, Num};

use super::{merged, random_hex, squeezed};
use crate::automation::watch::session_agent::from_automation;
use crate::base::json::{as_array, as_json, as_string};
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, json_text, text};

const BUILD_IT_YOURSELF: &str = "Write the mod yourself in `folder`, following `guide` (the CLAUDE.md of the mods folder): mod.json, index.html, then draft: false. \
Its address, to test it in your browser, is in `.address` there. If you cannot write in that folder, ask the user to allow it.";

fn unknown_mod(mods: &[ModInfo]) -> String {
    let ids: Vec<String> = mods.iter().map(|each| each.id.clone()).collect();
    (st().mods.mcp.unknown)(&ids)
}

fn no_place() -> ToolResult {
    Ok(failure((st().triggers.mcp.no_place_for_run)(f64::from(KEPT_PLACES))))
}

/// What a mod is asked for, cut to what a request holds.
fn request(call: &ToolCall<'_>) -> String {
    slice(trim(call.string("request")), 0, Some(MAX_MOD_REQUEST as i64))
}

pub(super) async fn list(call: ToolCall<'_>) -> ToolResult {
    let shown: Vec<Value> = call
        .api
        .mods()
        .into_iter()
        .map(|each| {
            let manifest = each.manifest;
            json!({ "id": each.id, "name": manifest.name, "description": manifest.description, "icon": manifest.icon, "folder": each.folder, "draft": manifest.draft })
        })
        .collect();
    Ok(json_text(&shown))
}

pub(super) async fn create(call: ToolCall<'_>) -> ToolResult {
    let request = request(&call);
    if request.is_empty() {
        return Ok(failure(st().mods.mcp.no_request));
    }
    let itself = call.own_id().is_some() && call.string("build") != "session";
    let automated = from_automation(call.calling().as_ref());
    if !itself && automated && !call.api.place_for_run() {
        return no_place();
    }
    let made = call.api.create_mod(&request, !itself, automated).await?;
    let (id, folder) = (made.r#mod.id, made.r#mod.folder);
    Ok(json_text(&if itself {
        json!({ "id": id, "folder": folder, "next": BUILD_IT_YOURSELF, "guide": call.api.mod_guide() })
    } else {
        json!({ "id": id, "folder": folder, "sessionId": made.session_id })
    }))
}

/// The settings asked of a mod over those it has; the error is the refusal.
fn asked_settings(call: &ToolCall<'_>, current: &ModInfo) -> Result<ModSettings, String> {
    let mcp = &st().triggers.mcp;
    if ["name", "icon", "refresh", "refreshTrigger"].iter().all(|key| !call.args.contains_key(*key)) {
        return Err(mcp.no_mod_change.to_owned());
    }
    let manifest = &current.manifest;
    let icon = match call.args.get("icon") {
        None => manifest.icon.clone(),
        Some(asked) => asked.as_str().map(ModIcon::from).filter(|icon| MOD_ICONS.contains(icon)).ok_or_else(|| {
            let icons: Vec<String> = MOD_ICONS.iter().map(|icon| icon.as_str().to_owned()).collect();
            (mcp.bad_icon)(&icons)
        })?,
    };
    let refresh = match call.args.get("refresh") {
        None => manifest.refresh,
        Some(asked) => asked.as_f64().filter(|refresh| MOD_REFRESH.contains(refresh)).map(Num).ok_or_else(|| (mcp.bad_refresh)(&MOD_REFRESH))?,
    };
    let refresh_trigger = match call.args.get("refreshTrigger") {
        None => manifest.refresh_trigger.clone(),
        Some(Value::String(none)) if none.is_empty() => None,
        Some(asked) => {
            let there = |id: &&str| is_trigger_id(id) && call.api.triggers().iter().any(|each| each.id == *id);
            Some(asked.as_str().filter(there).ok_or_else(|| mcp.bad_refresh_trigger.to_owned())?.to_owned())
        }
    };
    let name = match call.args.get("name") {
        None => manifest.name.clone(),
        Some(asked) => slice(&squeezed(as_string(asked, "")), 0, Some(MAX_MOD_NAME as i64)),
    };
    if name.is_empty() {
        return Err(mcp.no_name.to_owned());
    }
    // a name with "" keeps its value
    let env = current.env_set.iter().map(|name| ModEnvValue { name: name.clone(), value: String::new().into() }).collect();
    Ok(ModSettings { name, description: manifest.description.clone(), icon, refresh, refresh_trigger, env, logo: None })
}

pub(super) async fn configure(call: ToolCall<'_>) -> ToolResult {
    let mods = call.api.mods();
    let Some(current) = mods.iter().find(|each| each.id == call.string("id")) else { return Ok(failure(unknown_mod(&mods))) };
    let settings = asked_settings(&call, current)?;
    let shown = json!({ "id": current.id, "name": settings.name, "icon": settings.icon, "refresh": settings.refresh, "refreshTrigger": settings.refresh_trigger });
    call.api.configure_mod(&current.id, settings).await?;
    Ok(json_text(&shown))
}

pub(super) async fn update(call: ToolCall<'_>) -> ToolResult {
    let request = request(&call);
    if request.is_empty() {
        return Ok(failure(st().mods.mcp.no_request));
    }
    let automated = from_automation(call.calling().as_ref());
    if automated && !call.api.place_for_run() {
        return no_place();
    }
    Ok(match call.api.edit_mod(call.string("id"), &request, automated).await? {
        Some(session) => json_text(&json!({ "sessionId": session })),
        None => failure(unknown_mod(&call.api.mods())),
    })
}

pub(super) async fn delete(call: ToolCall<'_>) -> ToolResult {
    let deleted = call.api.delete_mod(call.string("id")).await?;
    Ok(if deleted { text("deleted") } else { failure(unknown_mod(&call.api.mods())) })
}

pub(super) async fn dashboards(call: ToolCall<'_>) -> ToolResult {
    let mods = call.api.mods();
    let name_of = |id: &str| mods.iter().find(|each| each.id == id).map(|each| &each.manifest.name);
    let shown: Vec<Value> = call
        .api
        .settings()
        .dashboards
        .unwrap_or_default()
        .iter()
        .map(|dashboard| {
            let tiles: Vec<Value> = dashboard.tiles.iter().map(|tile| merged(json!(tile), as_json(&json!({ "name": name_of(&tile.r#mod) })))).collect();
            json!({ "id": dashboard.id, "name": dashboard.name, "tiles": tiles })
        })
        .collect();
    Ok(json_text(&shown))
}

/// The refusal of a dashboard that is not there.
fn unknown_dashboard(dashboards: &[Dashboard]) -> ToolResult {
    let known: Vec<String> = dashboards.iter().map(|each| format!("{} ({})", each.id, each.name)).collect();
    Ok(failure((st().mods.mcp.unknown_dashboard)(&known)))
}

/// The tiles asked, placed on the grid; the error names those of no mod.
fn placed_tiles(asked: &Value, mods: &[ModInfo]) -> Result<Vec<shared::types::DashboardTile>, String> {
    let cell = |value: &Value| value.as_f64().filter(|cell| cell.is_finite()).map(Num);
    let asked: Vec<AskedTile> = as_array(asked)
        .iter()
        .filter(|tile| tile.is_object())
        .map(|tile| AskedTile { r#mod: as_string(&tile["mod"], "").to_owned(), x: cell(&tile["x"]), y: cell(&tile["y"]), w: cell(&tile["w"]), h: cell(&tile["h"]) })
        .collect();
    let find = |id: &str| mods.iter().find(|each| each.id == id);
    let unknown: Vec<String> =
        asked.iter().filter(|tile| find(&tile.r#mod).is_none()).map(|tile| if tile.r#mod.is_empty() { "?".to_owned() } else { tile.r#mod.clone() }).collect();
    if !unknown.is_empty() {
        let ids: Vec<String> = mods.iter().map(|each| each.id.clone()).collect();
        return Err((st().mods.mcp.unknown_tiles)(&unknown, &ids));
    }
    Ok(arrange_tiles(&asked, |id| {
        let (width, height) = find(id).map_or((380.0, 320.0), |found| (found.manifest.width.0, found.manifest.height.0));
        tile_size_of(width, height)
    }))
}

pub(super) async fn save_dashboard(call: ToolCall<'_>) -> ToolResult {
    let mut dashboards = call.api.settings().dashboards.unwrap_or_default();
    let id = call.string("id");
    let at = dashboards.iter().position(|each| !id.is_empty() && each.id == id);
    if !id.is_empty() && at.is_none() {
        return unknown_dashboard(&dashboards);
    }
    if at.is_none() && dashboards.len() >= MAX_DASHBOARDS {
        return Ok(failure((st().mods.mcp.too_many_dashboards)(MAX_DASHBOARDS as f64)));
    }
    let given = slice(&squeezed(call.string("name")), 0, Some(MAX_DASHBOARD_NAME as i64));
    let Some(name) = Some(given).filter(|name| !name.is_empty()).or_else(|| at.map(|at| dashboards[at].name.clone())).filter(|name| !name.is_empty()) else {
        return Ok(failure(st().mods.mcp.no_dashboard_name));
    };
    let tiles = placed_tiles(call.arg("tiles"), &call.api.mods())?;
    let saved = Dashboard { id: at.map_or_else(|| format!("d{}", random_hex(5)), |at| dashboards[at].id.clone()), name, tiles };
    let shown = json_text(&saved);
    match at {
        Some(at) => dashboards[at] = saved,
        None => dashboards.push(saved),
    }
    call.api.save_dashboards(dashboards).await?;
    Ok(shown)
}

pub(super) async fn delete_dashboard(call: ToolCall<'_>) -> ToolResult {
    let mut dashboards = call.api.settings().dashboards.unwrap_or_default();
    let id = call.string("id");
    if !dashboards.iter().any(|each| each.id == id) {
        return unknown_dashboard(&dashboards);
    }
    dashboards.retain(|each| each.id != id);
    call.api.save_dashboards(dashboards).await?;
    Ok(text("deleted"))
}
