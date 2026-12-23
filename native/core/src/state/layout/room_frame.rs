//! Where the room sits and how big it is, once moved with Alt+drag or zoomed with Alt+wheel (`src/state/room-frame.ts`).
//! The frame is kept relative to the room's own place (its largest 4:3 in its area), so it survives a resized window.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::{Point, Rect, bounded};

/// `x` and `y` in fractions of the room's size at its own place, `scale` from `MIN_ROOM_SCALE` to 1 (its own size).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct RoomFrame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

pub const DEFAULT_ROOM_FRAME: RoomFrame = RoomFrame { x: 0.0, y: 0.0, scale: 1.0 };
/// Smaller, the people and their tags stop being readable.
pub const MIN_ROOM_SCALE: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomName {
    Office,
    Lounge,
    Automata,
}

pub fn room_box(home: Rect, frame: RoomFrame) -> Rect {
    Rect { left: home.left + frame.x * home.width, top: home.top + frame.y * home.height, width: home.width * frame.scale, height: home.height * frame.scale }
}

fn frame_of(home: Rect, rect: Rect) -> RoomFrame {
    RoomFrame { x: (rect.left - home.left) / home.width, y: (rect.top - home.top) / home.height, scale: rect.width / home.width }
}

/// The frame with its scale bounded and the room wholly inside `bounds`.
pub fn clamp_room(frame: RoomFrame, home: Rect, bounds: Rect) -> RoomFrame {
    let room = room_box(home, RoomFrame { scale: bounded(frame.scale, MIN_ROOM_SCALE, 1.0), ..frame });
    let left = bounded(room.left, bounds.left, bounds.left.max(bounds.left + bounds.width - room.width));
    let top = bounded(room.top, bounds.top, bounds.top.max(bounds.top + bounds.height - room.height));
    frame_of(home, Rect { left, top, ..room })
}

pub fn pan_room(frame: RoomFrame, home: Rect, bounds: Rect, dx: f64, dy: f64) -> RoomFrame {
    clamp_room(RoomFrame { x: frame.x + dx / home.width, y: frame.y + dy / home.height, ..frame }, home, bounds)
}

/// Zoomed by `factor`, the point under the pointer staying under it (until the bounds push the room back in).
pub fn zoom_room(frame: RoomFrame, home: Rect, bounds: Rect, pointer: Point, factor: f64) -> RoomFrame {
    let room = room_box(home, frame);
    let scale = bounded(frame.scale * factor, MIN_ROOM_SCALE, 1.0);
    let (width, height) = (home.width * scale, home.height * scale);
    let left = pointer.x - (pointer.x - room.left) / room.width * width;
    let top = pointer.y - (pointer.y - room.top) / room.height * height;
    clamp_room(frame_of(home, Rect { left, top, width, height }), home, bounds)
}

/// The remembered frames, without whatever an older version or a broken value left there.
pub fn sanitize_room_frames(raw: &Value) -> BTreeMap<RoomName, RoomFrame> {
    let read = |key| {
        let frame = raw.get(key)?;
        let number = |key| frame.get(key).and_then(Value::as_f64);
        Some(RoomFrame { x: number("x")?, y: number("y")?, scale: number("scale")? })
    };
    let rooms = [(RoomName::Office, "office"), (RoomName::Lounge, "lounge"), (RoomName::Automata, "automata")];
    rooms.into_iter().filter_map(|(room, key)| Some((room, read(key)?))).collect()
}
