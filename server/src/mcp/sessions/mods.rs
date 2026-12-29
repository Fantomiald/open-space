//! Mods and their dashboards.

use crate::base::random_hex;
use serde_json::{Value, json};
use shared::accounts::app::KEPT_PLACES;
use shared::accounts::mods::{MAX_MOD_CALL, MAX_MOD_NAME, MAX_MOD_REQUEST, MAX_MOD_STORE, MOD_ICONS, MOD_REFRESH, is_mod_store_name};
use shared::accounts::tools::TOOL_LOGOS;
use shared::automation::triggers::is_trigger_id;
use shared::lists::dashboard_grid::{arrange_tiles, tile_size_of};
use shared::lists::dashboards::{MAX_DASHBOARD_NAME, MAX_DASHBOARDS};
use shared::types::{AskedTile, Dashboard, ModEnvValue, ModIcon, ModInfo, ModSettings, Num, PermissionMode};

use super::{merged, squeezed};
use crate::automation::watch::session_agent::from_automation;
use crate::base::json::{Json, as_array, as_json, as_string, stringify, stringify_pretty};
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, json_text, text};
use crate::mods::actions::{SAVE, SAVED, actions_of, is_reached, told_actions};

const BUILD_IT_YOURSELF: &str = "Write the mod yourself in `folder`, following `guide` (the CLAUDE.md of the mods folder): mod.json, index.html, then draft: false. \
Its address, to test it in your browser, is in `.address` there. If you cannot write in that folder, ask the user to allow it. \
Once it is ready, tell the user in two or three sentences what it shows, where its data comes from, and where to find it: the Mods button, under its name. Its Settings have “Edit with an agent” to ask for a change, and its name, its refresh and its keys.";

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
            let mut shown =
                json!({ "id": each.id, "name": manifest.name, "description": manifest.description, "icon": manifest.icon, "folder": each.folder, "draft": manifest.draft });
            if let Some(service) = manifest.connection {
                shown["service"] = json!(service);
            }
            shown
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
    let by_run = call.own_id().filter(|_| from_automation(call.calling().as_ref()));
    if !itself && by_run.is_some() && !call.api.place_for_run() {
        return no_place();
    }
    let made = call.api.create_mod(&request, !itself, by_run).await?;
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
    if ["name", "icon", "logo", "refresh", "refreshTrigger"].iter().all(|key| !call.args.contains_key(*key)) {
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
    // a logo asked; a new icon alone takes the logo off
    let logo = match call.args.get("logo") {
        None => call.args.contains_key("icon").then_some(None),
        Some(Value::String(none)) if none.is_empty() => Some(None),
        Some(asked) => {
            let shipped = asked.as_str().filter(|logo| TOOL_LOGOS.contains(logo)).ok_or_else(|| {
                let logos: Vec<String> = TOOL_LOGOS.iter().map(|logo| (*logo).to_owned()).collect();
                (mcp.bad_icon)(&logos)
            })?;
            Some(Some(shipped.to_owned()))
        }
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
    Ok(ModSettings { name, description: manifest.description.clone(), icon, refresh, refresh_trigger, env, logo })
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
    let by_run = call.own_id().filter(|_| from_automation(call.calling().as_ref()));
    if by_run.is_some() && !call.api.place_for_run() {
        return no_place();
    }
    Ok(match call.api.edit_mod(call.string("id"), &request, by_run).await? {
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

/// The catalogue, or one of its mods installed.
pub(super) async fn install(call: ToolCall<'_>) -> ToolResult {
    let catalog = call.api.catalog();
    let entry = trim(call.string("entry"));
    if entry.is_empty() {
        let installed = call.api.mods();
        let shown: Vec<Value> = catalog
            .iter()
            .map(|each| {
                let copies: Vec<&str> =
                    installed.iter().filter(|made| made.manifest.catalog.as_ref().is_some_and(|from| from.id == each.id)).map(|made| made.id.as_str()).collect();
                json!({ "entry": each.id, "name": each.name.en, "description": each.description.en, "installed": copies })
            })
            .collect();
        return Ok(json_text(&shown));
    }
    let another = call.arg("another").as_bool() == Some(true);
    let made = if catalog.iter().any(|each| each.id == entry) { call.api.install_mod(entry, another)? } else { None };
    Ok(match made {
        Some(made) => json_text(&json!({ "id": made.id, "name": made.manifest.name })),
        None => {
            let ids: Vec<String> = catalog.iter().map(|each| each.id.clone()).collect();
            failure((st().triggers.mcp.no_catalog_mod)(entry, &ids))
        }
    })
}

/// What a mod's page saved, read or replaced.
fn saved(call: &ToolCall<'_>, id: &str, writing: bool, given: &Json) -> ToolResult {
    let words = &st().mods.mcp;
    let name = given.get("name");
    if !writing && name.is_none() {
        return Ok(json_text(&call.api.saved_names(id)));
    }
    let Some(name) = name.and_then(Value::as_str).filter(|name| is_mod_store_name(name)) else { return Ok(failure(words.bad_name)) };
    if !writing {
        return Ok(text(stringify(&call.api.saved_in_mod(id, name))));
    }
    let too_big = || Ok(failure((words.bad_save)((MAX_MOD_STORE / 1024) as f64)));
    let Some(value) = given.get("value").filter(|value| stringify(value).len() <= MAX_MOD_STORE) else { return too_big() };
    if call.api.save_in_mod(id, name, value.clone()) { Ok(text("saved")) } else { too_big() }
}

async fn through(call: ToolCall<'_>, writing: bool) -> ToolResult {
    let words = &st().mods.mcp;
    let mods = call.api.mods();
    let Some(current) = mods.iter().find(|each| each.id == call.string("id")) else { return Ok(failure(unknown_mod(&mods))) };
    // a session whose caller is not listed could be anything
    let calling = call.calling();
    if writing && calling.as_ref().is_some_and(|session| session.permission_mode == PermissionMode::Plan) {
        return Ok(failure(st().triggers.mcp.planning));
    }
    let actions = actions_of(current);
    let asked = trim(call.string("action"));
    let given = as_json(call.arg("args"));
    let unreached = (current.manifest.connection.is_some() && !is_reached(current)).then(|| (words.unreached)(current.connected));
    if asked.is_empty() && !writing {
        let mut shown = json!({ "id": current.id, "name": current.manifest.name, "service": current.manifest.connection });
        if let Some(note) = unreached {
            shown["note"] = json!(note);
        }
        shown["read_mod"] = json!(told_actions(&actions, false));
        shown["act_on_mod"] = json!(told_actions(&actions, true));
        shown["saved"] = json!(call.api.saved_names(&current.id));
        return Ok(json_text(&shown));
    }
    let Some(action) = actions.iter().find(|each| each.name == asked && each.writes == writing) else {
        let names: Vec<String> = actions.iter().filter(|each| each.writes == writing).map(|each| each.name.to_owned()).collect();
        let none = (words.no_action)(asked, &names);
        return Ok(failure(unreached.map_or(none.clone(), |note| format!("{note} {none}"))));
    };
    if action.name == SAVED || action.name == SAVE {
        return saved(&call, &current.id, writing, given);
    }
    if stringify(&Value::Object(given.clone())).len() > MAX_MOD_CALL {
        return Ok(failure((words.bad_save)((MAX_MOD_CALL / 1024) as f64)));
    }
    let answer = call.api.call_mod(current, action.name, given.clone(), writing).await?;
    if answer.ok {
        return Ok(match answer.value {
            Some(Value::String(said)) => text(said),
            None | Some(Value::Null) => text("done"),
            Some(value) => json_text(&value),
        });
    }
    let message = answer.message.unwrap_or_default();
    Ok(failure(match answer.fields.filter(|fields| !fields.is_empty()) {
        Some(fields) => format!("{message}\n{}\n{}", words.to_fill, stringify_pretty(&fields)),
        None => message,
    }))
}

pub(super) async fn read(call: ToolCall<'_>) -> ToolResult {
    through(call, false).await
}

pub(super) async fn act(call: ToolCall<'_>) -> ToolResult {
    through(call, true).await
}
