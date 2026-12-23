//! The same verdicts as node gives, message by message of contract/samples/: for a phone under each permission, a phone
//! with full access and a linked computer; and devices.json passed from one server to the other. It goes away with
//! server/, whose rules it reads.

use serde_json::{Value, json};
use shared::types::{DeviceKind, DevicePermissions, DeviceVia};

use super::*;
use crate::devices::linked::computer_scope::{computer_may, computer_scope, for_computer};
use crate::devices::linked::device_scope::{device_may, device_scope, for_device};
use crate::devices::linked::devices::Devices;

const SCRIPT: &str = r"
import { readFileSync } from 'node:fs';
const { deviceMay, deviceScope, forDevice } = await import('./server/device-scope.ts');
const { computerMay, computerScope, forComputer } = await import('./server/computer-scope.ts');
const lines = (file) => readFileSync('contract/samples/' + file, 'utf8').trim().split('\n').map((line) => JSON.parse(line));
const [every, some] = JSON.parse(process.argv[1]);
console.log(JSON.stringify({
  may: lines('client.jsonl').map((m) => [computerMay(m), every.map((p) => [undefined, 'mobile', 'computer'].map((kind) => deviceMay(m, p, kind)))]),
  sees: lines('server.jsonl').map((m) => [forComputer(m), some.map((p) => forDevice(m, p))]),
  scopes: [computerScope(), every.map((p) => deviceScope(p))],
}));
";

fn permissions(bits: u32) -> DevicePermissions {
    let on = |bit: u32| bits & (1 << bit) != 0;
    DevicePermissions { notes: on(0), files: on(1), branches: on(2), triggers: on(3), preferences: on(4), full: on(5) }
}

#[test]
fn gives_the_verdicts_node_gives() {
    let every: Vec<DevicePermissions> = (0..64).map(permissions).collect();
    // what a phone is sent turns on one permission at a time
    let some: Vec<DevicePermissions> = [0, 1, 2, 4, 8, 16, 31, 32].map(permissions).into();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let ran =
        std::process::Command::new("node").args(["--input-type=module", "-e", SCRIPT, &json!([every, some]).to_string()]).current_dir(root).output().expect("node is installed");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let node: Value = serde_json::from_slice(&ran.stdout).unwrap();

    let kinds = [None, Some(DeviceKind::Mobile), Some(DeviceKind::Computer)];
    let client = samples("client.jsonl");
    for (line, verdicts) in client.iter().zip(node["may"].as_array().unwrap()) {
        let message = sent(line.clone());
        let phones: Vec<Vec<bool>> = every.iter().map(|permissions| kinds.iter().map(|kind| device_may(&message, permissions, kind.as_ref())).collect()).collect();
        assert_eq!(json!([computer_may(&message), phones]), *verdicts, "{line}");
    }
    let server = samples("server.jsonl");
    let told = |shown: Option<std::borrow::Cow<'_, shared::types::ServerMessage>>| shown.map_or(Value::Null, |shown| serde_json::to_value(shown).unwrap());
    for (line, verdicts) in server.iter().zip(node["sees"].as_array().unwrap()) {
        let message = said(line.clone());
        let phones: Vec<Value> = some.iter().map(|permissions| told(for_device(&message, permissions))).collect();
        assert_eq!(json!([told(for_computer(&message)), phones]), *verdicts, "{line}");
    }
    assert_eq!((client.len(), server.len()), (node["may"].as_array().unwrap().len(), node["sees"].as_array().unwrap().len()));
    // in the order a page is told them
    assert_eq!(json!([computer_scope(), every.iter().map(device_scope).collect::<Vec<_>>()]), node["scopes"]);
}

/// A phone linked by the old server: its key made and its nonces signed by WebCrypto, as the /link page does.
const OLD_SERVER: &str = r"
const { Devices } = await import('./server/devices.ts');
const [file, step, told] = process.argv.slice(1);
const { subtle } = globalThis.crypto;
const devices = new Devices({ file });
const sign = async (key, nonce) => nonce + '.' + Buffer.from(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, key, Buffer.from(nonce))).toString('base64url');
if (step === 'link') {
  const pair = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const { kty, crv, x, y } = await subtle.exportKey('jwk', pair.publicKey);
  const offer = devices.createOffer('tailscale');
  const { requestId } = await devices.link({ id: offer.id, code: offer.code, nonce: 'n'.repeat(22), name: 'iPhone', publicKey: { kty, crv, x, y } }, 'tailscale');
  devices.decide(requestId, true);
  const { cookie, device } = devices.claim(requestId, offer.code, 'tailscale');
  devices.setPush(device.id, { endpoint: 'https://fcm.googleapis.com/fcm/send/abc', p256dh: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4', auth: 'BTBZMqHH6r4Tts7J_aSIgg' });
  devices.setApns(device.id, { token: 'a'.repeat(64), sandbox: true });
  devices.setActivity(device.id, 'b'.repeat(64));
  devices.touch(device.id, '100.64.0.1');
  console.log(JSON.stringify({ cookie, id: device.id, key: await subtle.exportKey('jwk', pair.privateKey) }));
} else {
  const { cookie, id, key, nonce } = JSON.parse(told);
  if (step === 'sign') {
    const signer = await subtle.importKey('jwk', key, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign']);
    console.log(JSON.stringify(await sign(signer, nonce)));
  } else {
    console.log(JSON.stringify([devices.authenticate(cookie, 'tailscale')?.id, devices.list().map((d) => [d.name, d.notifications]), devices.pushTargets().length, devices.apnsTargets()]));
  }
}
";

fn old_server(file: &std::path::Path, step: &str, told: &Value) -> Value {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let ran = std::process::Command::new("node")
        .args(["--input-type=module", "-e", OLD_SERVER, &file.to_string_lossy(), step, &told.to_string()])
        .current_dir(root)
        .output()
        .expect("node is installed");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    serde_json::from_slice(&ran.stdout).unwrap()
}

#[test]
fn keeps_a_phone_linked_from_one_server_to_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("devices.json");
    let mut phone = old_server(&file, "link", &json!({}));
    let open = || Devices::new(Some(file.clone()), crate::base::now_ms, |_| {});
    let devices = open();
    let (id, cookie) = (phone["id"].as_str().unwrap().to_owned(), phone["cookie"].as_str().unwrap().to_owned());
    assert_eq!(devices.authenticate(&cookie, &DeviceVia::Tailscale).map(|device| device.id), Some(id.clone()));
    phone["nonce"] = json!(devices.challenge(&id));
    let proof = old_server(&file, "sign", &phone);
    assert!(devices.proof_valid(&id, proof.as_str()), "a proof as a browser signs it");
    // written by this server, read by the old one
    assert!(devices.rename(&id, "Renamed").unwrap());
    let apple = json!([{ "deviceId": id, "registration": { "token": "a".repeat(64), "sandbox": true }, "activity": "b".repeat(64) }]);
    assert_eq!(old_server(&file, "read", &phone), json!([id, [["Renamed", true]], 1, apple]));
}
