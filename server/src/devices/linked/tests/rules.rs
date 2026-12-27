//! What each kind of device may send and is sent, and the scopes a page is told, against fixtures/device-rules.json:
//! the rules written down, so that a change of them shows in a review. The page's tests read the scopes there too.
//! After a change made on purpose: `SNOWKITE_RECORD=1 cargo test device_rules`, then read the diff.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use shared::types::{DeviceKind, DevicePermissions};

use super::*;
use crate::devices::linked::computer_scope::{computer_may, for_computer};
use crate::devices::linked::device_scope::{device_may, device_scope, for_device};

const RECORDED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/device-rules.json");

fn permissions(bits: u32) -> DevicePermissions {
    let on = |bit: u32| bits & (1 << bit) != 0;
    DevicePermissions { notes: on(0), files: on(1), branches: on(2), triggers: on(3), preferences: on(4), full: on(5) }
}

/// Four verdicts a character, the last one padded.
fn hex(bits: &[bool]) -> String {
    bits.chunks(4).map(|four| format!("{:x}", (0..4).fold(0, |all, at| all * 2 + u8::from(four.get(at).copied().unwrap_or(false))))).collect()
}

/// The verdicts of every sample, by type of message.
fn table(file: &str, verdict: impl Fn(Value) -> String) -> BTreeMap<String, BTreeSet<String>> {
    let mut found = BTreeMap::<String, BTreeSet<String>>::new();
    for line in samples(file) {
        found.entry(line["t"].as_str().unwrap().to_owned()).or_default().insert(verdict(line));
    }
    found
}

#[test]
fn device_rules_are_the_ones_written_down() {
    let every: Vec<DevicePermissions> = (0..64).map(permissions).collect();
    // what a phone is sent turns on one permission at a time
    let some: Vec<DevicePermissions> = [0, 1, 2, 4, 8, 16, 31, 32].map(permissions).into();
    let kinds = [None, Some(DeviceKind::Mobile), Some(DeviceKind::Computer)];
    // a computer's verdict, then a device's under each permission and kind of pairing
    let may = table("client.jsonl", |line| {
        let message = sent(line);
        let verdicts: Vec<bool> = every.iter().flat_map(|permissions| kinds.iter().map(|kind| device_may(&message, permissions, kind.as_ref()))).collect();
        format!("{} {}", u8::from(computer_may(&message)), hex(&verdicts))
    });
    // for a computer then for each of `some`: `-` not told, `=` told whole, `~` told in part
    let sees = table("server.jsonl", |line| {
        let message = said(line);
        let whole = serde_json::to_value(&message).unwrap();
        let told = std::iter::once(for_computer(&message)).chain(some.iter().map(|permissions| for_device(&message, permissions)));
        told.map(|shown| match shown {
            None => '-',
            Some(shown) if serde_json::to_value(shown.as_ref()).unwrap() == whole => '=',
            Some(_) => '~',
        })
        .collect()
    });
    // the two the page's tests use: every permission but full access, and full access alone
    let scopes = json!({ "everything": device_scope(&permissions(31)), "full": device_scope(&permissions(32)) });
    let found = json!({ "scopes": scopes, "may": may, "sees": sees });

    if std::env::var_os("SNOWKITE_RECORD").is_some() {
        std::fs::write(RECORDED, format!("{}\n", serde_json::to_string_pretty(&found).unwrap())).unwrap();
    }
    let recorded: Value = serde_json::from_str(&std::fs::read_to_string(RECORDED).unwrap()).unwrap();
    for part in ["may", "sees"] {
        let types: BTreeSet<&String> = [&recorded, &found].iter().flat_map(|of| of[part].as_object().unwrap().keys()).collect();
        let differ: Vec<&String> = types.into_iter().filter(|kind| recorded[part][kind.as_str()] != found[part][kind.as_str()]).collect();
        assert!(differ.is_empty(), "what a device {part} changed for: {differ:?}");
    }
    assert_eq!(found["scopes"], recorded["scopes"]);
}
