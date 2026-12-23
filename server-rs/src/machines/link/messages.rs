//! server/machine-messages.ts: the filter between this computer and a machine it drives, which is not trusted with
//! anything here. Coming in: a type not listed is nothing, what is kept is rebuilt field by field, and every id gets the
//! machine's prefix, so a machine only ever names its own sessions. Going out: the prefix comes off, another's id is
//! refused.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Map, Value};
use shared::types::{ClientMessage, ServerMessage};

use super::shapes::{self, Reading};
use crate::devices::linked::computer_scope::computer_may;

/// A message of the machine `machine` as this computer takes it; None when it gets nothing of it. `home`: this
/// computer's, for the folders a machine's settings write with `~`.
pub fn from_machine(machine: &str, raw: &Value, home: &str) -> Option<ServerMessage> {
    let kind = raw.get("t")?.as_str()?;
    // a shape that panicked, on something no one thought of, would end the link without a word
    catch_unwind(AssertUnwindSafe(|| {
        let mut reading = Reading::new(machine, home);
        let mut message = Map::new();
        if kind == "hello" {
            let Value::Object(mut hello) = reading.read(shapes::hello(), raw)? else { return None };
            message.insert("t".into(), "machine".into());
            message.insert("id".into(), machine.into());
            message.insert("sessions".into(), hello.shift_remove("sessions")?);
            message.insert("hello".into(), hello.into());
        } else {
            let (shape, here) = shapes::message(kind)?;
            let Value::Object(found) = reading.read(shape, raw)? else { return None };
            message.insert("t".into(), kind.into());
            message.extend(found);
            if here {
                message.insert("machine".into(), machine.into());
            }
        }
        serde_json::from_value(message.into()).ok()
    }))
    .ok()
    .flatten()
}

/// A message of the page as the machine `machine` takes it: its ids without the prefix; None when one is not of that
/// machine, or when a linked computer may not send it (computer_scope): nothing else leaves this computer.
pub fn to_machine(machine: &str, message: &ClientMessage) -> Option<ClientMessage> {
    let Ok(Value::Object(mut out)) = serde_json::to_value(message) else { return None };
    if out.shift_remove("machine").is_some_and(|named| named != machine) {
        return None;
    }
    let own = |id: &Value| Some(Value::from(id.as_str()?.strip_prefix(machine)?.strip_prefix('_')?));
    for key in ["sessionId", "terminalId", "questionId"] {
        if let Some(id) = out.get_mut(key) {
            *id = own(id)?;
        }
    }
    if let ClientMessage::LimitAnswer { sessions: Some(sessions), .. } = message {
        let sessions = sessions.iter().map(|id| own(&Value::from(id.as_str()))).collect::<Option<Vec<_>>>()?;
        out.insert("sessions".into(), sessions.into());
    }
    let sent = serde_json::from_value(Value::Object(out)).ok()?;
    computer_may(&sent).then_some(sent)
}
