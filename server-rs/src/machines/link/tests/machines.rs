//! server/machines.test.ts, and the certificate check the old server leaves to Node.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use shared::types::{DeviceKind, DeviceVia};

use super::{ADDRESS, HOST, Plain, StandIn, local};
use crate::base::json as js;
use crate::devices::linked::devices::parse_device_key;
use crate::i18n::st;
use crate::machines::link::{Machine, Machines, PairOptions};

fn folder() -> (tempfile::TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("machines.json");
    (folder, file)
}

/// Pairs with the stand-in, its user answering as soon as asked; the digits each side showed.
async fn pair(machines: &Machines, machine: &StandIn, allow: bool) -> (Result<Machine, String>, String, String) {
    let shown = RefCell::new((String::new(), String::new()));
    let link = machine.offer();
    let on_code = |code: &str| *shown.borrow_mut() = (code.to_owned(), machine.approve(allow).unwrap_or_default());
    let dial = machine.dial();
    let paired = machines.pair(PairOptions { link: &link, name: "my laptop", on_code: &on_code, dial: &dial, poll: Duration::from_millis(5) }).await;
    let (here, there) = shown.into_inner();
    (paired, here, there)
}

async fn refused(machines: &Machines, link: &str, dial: &Plain, on_code: &dyn Fn(&str)) -> String {
    machines.pair(PairOptions { link, name: "l", on_code, dial, poll: Duration::from_millis(5) }).await.expect_err("no machine")
}

fn stored(file: &Path) -> Value {
    js::parse(&fs::read_to_string(file).unwrap()).unwrap()
}

/// shows the same 6 digits on both sides, then keeps its cookie and a key of its own, readable by the user only
#[tokio::test]
async fn shows_the_same_digits_then_keeps_its_cookie_and_a_key() {
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        let machines = Machines::new(file.clone());
        let (paired, here, there) = pair(&machines, &machine, true).await;
        let paired = paired.unwrap();
        assert!(here.len() == 6 && here.bytes().all(|byte| byte.is_ascii_digit()), "{here}");
        assert_eq!(here, there);
        assert_eq!((paired.name.as_str(), paired.address.as_str()), ("box", ADDRESS));
        assert!(paired.id.len() == 8 && paired.id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()), "{}", paired.id);
        let devices = machine.devices.list();
        assert_eq!((devices[0].kind.clone(), devices[0].name.as_str()), (DeviceKind::Computer, "my laptop"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(Machines::new(file.clone()).list(), std::slice::from_ref(&paired));
        // the file holds what the old server reads: the cookie, and the private key as Node writes it
        let entry = &stored(&file)["machines"][0];
        assert_eq!(entry["cookie"].as_str().map(str::len), Some(56));
        for part in ["x", "y", "d"] {
            assert_eq!(entry["key"][part].as_str().map(str::len), Some(43), "{part}");
        }
        assert_eq!((entry["key"]["kty"].as_str(), entry["key"]["crv"].as_str()), (Some("EC"), Some("P-256")));
        let said = format!("{paired:?}");
        assert!(!said.contains(entry["cookie"].as_str().unwrap()) && !said.contains(entry["key"]["d"].as_str().unwrap()), "{said}");
    })
    .await;
}

/// says why when the machine says no, has no link waiting, or has no room
#[tokio::test]
async fn says_why_when_the_machine_says_no_or_has_no_room() {
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        let machines = Machines::new(file);
        assert_eq!(pair(&machines, &machine, false).await.0.unwrap_err(), st().machines.refused);
        let stale = machine.offer();
        machine.devices.cancel_offer();
        assert_eq!(refused(&machines, &stale, &machine.dial(), &|_| {}).await, st().machines.closed);
        let crowded = |_: &str| {
            machine.approve(true);
            let key = json!({ "kty": "EC", "crv": "P-256", "x": "axfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpY", "y": "T-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU" });
            for _ in 0..5 {
                machine.devices.link_trusted("phone".into(), parse_device_key(&key).unwrap(), DeviceVia::Tailscale).unwrap();
            }
        };
        assert_eq!(refused(&machines, &machine.offer(), &machine.dial(), &crowded).await, st().machines.no_room);
        assert_eq!(machines.list(), []);
    })
    .await;
}

/// takes one machine at most
#[tokio::test]
async fn takes_one_machine_at_most() {
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        let machines = Machines::new(file);
        pair(&machines, &machine, true).await.0.unwrap();
        assert_eq!(pair(&machines, &machine, true).await.0.unwrap_err(), st().machines.full);
        assert_eq!(machines.list().len(), 1);
    })
    .await;
}

/// asks nothing of an address that is not a Tailscale name
#[tokio::test]
async fn asks_nothing_of_an_address_that_is_not_a_tailscale_name() {
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        let machines = Machines::new(file);
        let dial = machine.dial();
        let offer = machine.offer();
        for link in [offer.replace("https:", "http:"), offer.replace(HOST, "10.0.0.2"), offer.replace(HOST, "example.com")] {
            assert_eq!(refused(&machines, &link, &dial, &|_| {}).await, st().machines.address);
        }
        assert_eq!(dial.dialled.get(), 0);
    })
    .await;
}

/// gives up when the user cancels, and says so when nothing answers
#[tokio::test]
async fn gives_up_when_the_user_cancels_and_says_so_when_nothing_answers() {
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        let machines = Machines::new(file);
        let (link, dial, stop) = (machine.offer(), machine.dial(), Rc::new(tokio::sync::Notify::new()));
        let cancel = stop.clone();
        let on_code = move |_: &str| cancel.notify_one();
        // the user's cancel drops the pairing, as the page's `machineLinkCancel` will
        tokio::select! {
            biased;
            () = stop.notified() => {}
            paired = machines.pair(PairOptions { link: &link, name: "l", on_code: &on_code, dial: &dial, poll: Duration::from_millis(5) }) => panic!("{paired:?}"),
        }
        let asked = dial.dialled.get();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(dial.dialled.get(), asked);
        let link = machine.offer();
        machine.close();
        assert_eq!(refused(&machines, &link, &machine.dial(), &|_| {}).await, (st().machines.unreachable)(ADDRESS));
    })
    .await;
}

/// renames, forgets, and drops the key of one that revoked this computer, which leaves room for another
#[tokio::test]
async fn renames_forgets_and_drops_the_key_of_one_that_revoked() {
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        let machines = Machines::new(file.clone());
        let paired = pair(&machines, &machine, true).await.0.unwrap();
        assert!(machines.rename(&paired.id, "  The box in the cupboard ").unwrap());
        assert!(!machines.rename(&paired.id, "   ").unwrap());
        assert_eq!(machines.get(&paired.id).unwrap().name, "The box in the cupboard");
        machines.revoke(&paired.id).unwrap();
        assert_eq!(stored(&file), json!({ "machines": [{ "id": paired.id, "name": "The box in the cupboard", "address": ADDRESS }] }));
        let again = pair(&machines, &machine, true).await.0.unwrap();
        assert_eq!(machines.list().iter().map(|each| each.id.clone()).collect::<Vec<_>>(), std::slice::from_ref(&again.id));
        assert!(machines.remove(&again.id).unwrap());
        assert!(!machines.remove(&again.id).unwrap());
        assert_eq!(Machines::new(file).list(), []);
    })
    .await;
}

/// drops an entry whose address or id is not one, and sets an unreadable file aside
#[test]
fn drops_an_entry_that_is_not_one_and_sets_an_unreadable_file_aside() {
    let (_folder, file) = folder();
    let entries = json!({ "machines": [{ "id": "abcd1234", "name": "x", "address": "https://example.com" }, { "id": "../x", "name": "y", "address": ADDRESS }] });
    fs::write(&file, entries.to_string()).unwrap();
    assert_eq!(Machines::new(file.clone()).list(), []);
    fs::write(&file, "not json").unwrap();
    assert_eq!(Machines::new(file.clone()).list(), []);
    assert!(!file.exists());
}

#[test]
fn keeps_the_fields_of_an_entry_it_does_not_know() {
    let (_folder, file) = folder();
    let entry = json!({ "id": "abcd1234", "name": "x", "address": ADDRESS, "colour": "green" });
    fs::write(&file, json!({ "machines": [entry] }).to_string()).unwrap();
    assert!(Machines::new(file.clone()).rename("abcd1234", "y").unwrap());
    assert_eq!(stored(&file)["machines"][0]["colour"], "green");
}

/// What a computer is told of one that is not who it says: nothing is sent to it.
#[tokio::test]
async fn refuses_a_certificate_no_authority_of_this_computer_signed() {
    use std::process::Command;
    use std::sync::Arc;
    use tokio::net::{TcpListener, TcpStream};
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls;
    use tokio_rustls::rustls::pki_types::pem::PemObject;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};

    use crate::base::environment::Environment;
    use crate::machines::link::Tls;

    let folder = tempfile::tempdir().unwrap();
    let openssl = |line: &str| {
        let out = Command::new("openssl").args(line.split(' ')).current_dir(folder.path()).output().expect("openssl");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    fs::write(folder.path().join("san"), format!("subjectAltName=DNS:{HOST}\n")).unwrap();
    openssl("req -newkey rsa:2048 -nodes -x509 -days 2 -subj /CN=test -keyout ca.key -out ca.pem");
    openssl(&format!("req -newkey rsa:2048 -nodes -subj /CN={HOST} -keyout box.key -out box.csr"));
    openssl("x509 -req -days 2 -in box.csr -CA ca.pem -CAkey ca.key -set_serial 1 -extfile san -out box.pem");
    let chain = vec![CertificateDer::from_pem_file(folder.path().join("box.pem")).unwrap()];
    let key = PrivateKeyDer::from_pem_file(folder.path().join("box.key")).unwrap();
    #[allow(deprecated)]
    let config = rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(chain, key).unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shaken = Rc::new(Cell::new(0));
    let serve = async {
        while let Ok((stream, _)) = listener.accept().await {
            if acceptor.accept(stream).await.is_ok() {
                shaken.set(shaken.get() + 1);
            }
        }
    };
    let try_it = async {
        let mut known = Environment::new();
        known.insert("NODE_EXTRA_CA_CERTS".to_owned(), folder.path().join("ca.pem").to_str().unwrap().to_owned());
        let reach = async |tls: &Tls, name: &str| tls.secure(name, Box::new(TcpStream::connect(address).await.unwrap())).await.is_ok();
        assert!(!reach(&Tls::new(&Environment::new()), HOST).await, "an unknown authority");
        assert!(!reach(&Tls::new(&known), "other.example.ts.net").await, "a certificate of another name");
        assert!(reach(&Tls::new(&known), HOST).await, "the right one");
    };
    tokio::select! {
        () = serve => {}
        () = try_it => {}
    }
}

/// machines.json goes both ways: the old server opens what this one saved, and this one what the old server saves.
#[tokio::test]
async fn opens_the_file_of_the_old_server_and_saves_one_it_opens() {
    /// Reads the file as the old server does, then puts a machine of its own there.
    const SCRIPT: &str = "
        import { createPrivateKey, generateKeyPairSync } from 'node:crypto';
        import { writeFileSync } from 'node:fs';
        import { Machines } from './server/machines.ts';
        const file = process.argv[1];
        const read = new Machines(file).list();
        for (const each of read) createPrivateKey({ key: { ...each.key }, format: 'jwk' });
        console.log(read.filter((each) => each.cookie).length);
        const key = generateKeyPairSync('ec', { namedCurve: 'P-256' }).privateKey.export({ format: 'jwk' });
        const cookie = 'c'.repeat(12) + '.' + 't'.repeat(43);
        writeFileSync(file, JSON.stringify({ machines: [{ id: 'abcd1234', name: 'old', address: 'https://box.example.ts.net', cookie, key }] }));
    ";
    local(async {
        let (machine, (_folder, file)) = (StandIn::new().await, folder());
        pair(&Machines::new(file.clone()), &machine, true).await.0.unwrap();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let run = std::process::Command::new("node").args(["--input-type=module", "-e", SCRIPT, file.to_str().unwrap()]).current_dir(root).output();
        let Some(output) = run.ok().filter(|output| output.status.success() || Path::new(root).join("server/machines.ts").exists()) else {
            assert!(std::env::var_os("CI").is_none(), "Node and server/ are needed to try the file both ways");
            return;
        };
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1");
        let old = Machines::new(file).get("abcd1234").expect("the old server's machine");
        assert!(old.cookie.is_some() && old.key.is_some_and(|key| key.key().is_some()), "its key signs here");
    })
    .await;
}
