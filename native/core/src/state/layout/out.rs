//! A window taken out of Snowkite: a session, a mod or a browser in a window of its own, over the other apps
//! (`src/state/out.ts`). Its key names what it shows: one window per key, wherever it is asked for.

use super::Size;
use crate::rules::simulator::SIMULATOR_LANE;

/// The height of the title bar of a mod's window (`src/state/mods.ts`).
pub const MOD_HEAD: f64 = 51.0;

#[derive(Debug, Clone, PartialEq)]
pub enum OutTarget {
    Session { session_id: String },
    Mod { mod_id: String },
    Browser { session_id: String, lane: u8 },
}

/// `session:<id>`, `mod:<id>`, `browser:<session id>:<lane>`
pub fn out_key(target: &OutTarget) -> String {
    match target {
        OutTarget::Session { session_id } => format!("session:{session_id}"),
        OutTarget::Mod { mod_id } => format!("mod:{mod_id}"),
        OutTarget::Browser { session_id, lane } => format!("browser:{session_id}:{lane}"),
    }
}

pub fn parse_out(key: &str) -> Option<OutTarget> {
    let mut parts = key.split(':');
    let (kind, id, lane) = (parts.next()?, parts.next()?, parts.next());
    let word = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if !word(id) || parts.next().is_some() {
        return None;
    }
    let id = id.to_owned();
    match (kind, lane) {
        ("session", None) => Some(OutTarget::Session { session_id: id }),
        ("mod", None) => Some(OutTarget::Mod { mod_id: id }),
        ("browser", Some(lane)) if (1..=2).contains(&lane.len()) && lane.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(OutTarget::Browser { session_id: id, lane: lane.parse().ok()? })
        }
        _ => None,
    }
}

/// The page of that window. Ids hold letters, digits, `_` and `-`: only the colons are escaped.
pub fn out_path(target: &OutTarget) -> String {
    format!("/?out={}", out_key(target).replace(':', "%3A"))
}

/// The link that puts it back in the main window: `#session=<id>`, `#mod=<id>`, `#browser=<id>:<lane>`.
pub fn back_hash(target: &OutTarget) -> String {
    out_key(target).replacen(':', "=", 1)
}

pub fn parse_back_hash(hash: &str) -> Option<OutTarget> {
    let (kind, rest) = hash.strip_prefix('#').unwrap_or(hash).split_once('=')?;
    if kind.contains(':') {
        return None;
    }
    parse_out(&format!("{kind}:{rest}"))
}

/// Whether the window is about that session: its conversation or one of its browsers.
pub fn is_of_session(target: &OutTarget, session: &str) -> bool {
    match target {
        OutTarget::Session { session_id } | OutTarget::Browser { session_id, .. } => session_id == session,
        OutTarget::Mod { .. } => false,
    }
}

/// The size a window opens at, before the user resizes it. `of_mod` is the mod's own size.
pub fn out_size(target: &OutTarget, of_mod: Option<Size>) -> Size {
    match target {
        OutTarget::Session { .. } => Size { width: 520.0, height: 720.0 },
        OutTarget::Mod { .. } => {
            let own = of_mod.unwrap_or(Size { width: 360.0, height: 280.0 });
            Size { height: own.height + MOD_HEAD, ..own }
        }
        OutTarget::Browser { lane, .. } if u64::from(*lane) == SIMULATOR_LANE => Size { width: 360.0, height: 800.0 },
        OutTarget::Browser { .. } => Size { width: 640.0, height: 396.0 },
    }
}
