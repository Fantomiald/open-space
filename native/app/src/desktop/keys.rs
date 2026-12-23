//! The keys the server has the app seal, in the form Chromium's `safeStorage` gives them: the installed app and this
//! one open each other's with the same key of the system, so the vault's file is not rewritten by the move.
//! Nothing here logs: neither a value nor a key is ever said.

#[cfg(any(windows, test))]
use std::path::Path;
use std::sync::OnceLock;

use aes::Aes128;
use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, OsRng};
use aes_gcm::{Aes256Gcm, KeyInit};
#[cfg(any(target_os = "macos", windows, test))]
use base64::Engine;
#[cfg(any(target_os = "macos", windows, test))]
use base64::engine::general_purpose::STANDARD;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};

use crate::Place;

/// The installed app's name for the system: its package's, not the one under its icon.
const APP: &str = if cfg!(test) { "open-space-test" } else { "open-space" };

#[derive(Default)]
pub struct SavedKeys;

impl Place for SavedKeys {}

/// None where the system keeps no key: never written in clear.
pub fn seal(clear: &str) -> Option<Vec<u8>> {
    sealer()?.seal(clear)
}

/// None for what cannot be opened, which the server counts as a key that is missing.
pub fn open(sealed: &[u8]) -> Option<String> {
    sealer()?.open(sealed)
}

/// What keeps the keys, as the server is told (`OPEN_SPACE_VAULT_STORAGE`). None where the system gives no key (there
/// is none, it is refused, it does not open): no vault then, rather than keys that look saved and are gone at the next
/// launch.
pub fn storage() -> Option<&'static str> {
    storage_of(sealer())
}

fn storage_of(key: Option<&Sealer>) -> Option<&'static str> {
    let name = if cfg!(target_os = "macos") {
        "keychain"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    key.map(|_| name)
}

/// The system's key, asked for once a launch, so that a refusal is not asked again at every value. The first call of
/// [`seal`], [`open`] or [`storage`] may wait for the system's own question: not on the window's thread.
fn sealer() -> Option<&'static Sealer> {
    static SEALER: OnceLock<Option<Sealer>> = OnceLock::new();
    SEALER.get_or_init(system).as_ref()
}

#[cfg(target_os = "macos")]
fn system() -> Option<Sealer> {
    keychain(&store(), APP)
}

/// A test gets a store in memory. Rune gives one by itself only once some test has built an app.
#[cfg(target_os = "macos")]
fn store() -> rune::credentials::Credentials {
    use rune::credentials::Credentials;
    if cfg!(test) { Credentials::memory() } else { Credentials::system() }
}

#[cfg(windows)]
fn system() -> Option<Sealer> {
    let data = std::path::PathBuf::from(std::env::var_os("APPDATA")?);
    local_state(&data.join(APP), dpapi::protect, dpapi::unprotect)
}

#[cfg(target_os = "linux")]
fn system() -> Option<Sealer> {
    let keyring = keyring_of(|name| std::env::var(name).ok())?;
    linux::password(keyring, APP).map(|password| Sealer::linux(&password))
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn system() -> Option<Sealer> {
    None
}

enum Key {
    Cbc([u8; 16]),
    Gcm([u8; 32]),
}

const IV: [u8; 16] = [b' '; 16];
const NONCE: usize = 12;

impl Key {
    fn derived(password: &[u8], rounds: u32) -> Key {
        let mut key = [0; 16];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", rounds, &mut key);
        Key::Cbc(key)
    }

    fn encrypt(&self, clear: &[u8]) -> Option<Vec<u8>> {
        match self {
            Key::Cbc(key) => {
                let mut buffer = vec![0; clear.len() / 16 * 16 + 16];
                buffer[..clear.len()].copy_from_slice(clear);
                let cipher = cbc::Encryptor::<Aes128>::new(key.into(), &IV.into());
                cipher.encrypt_padded_mut::<Pkcs7>(&mut buffer, clear.len()).ok()?;
                Some(buffer)
            }
            Key::Gcm(key) => {
                let mut nonce = [0; NONCE];
                OsRng.fill_bytes(&mut nonce);
                let sealed = Aes256Gcm::new(key.into()).encrypt(&nonce.into(), clear).ok()?;
                Some([nonce.as_slice(), &sealed].concat())
            }
        }
    }

    fn decrypt(&self, data: &[u8]) -> Option<Vec<u8>> {
        match self {
            Key::Cbc(key) => {
                let mut buffer = data.to_vec();
                let cipher = cbc::Decryptor::<Aes128>::new(key.into(), &IV.into());
                let length = cipher.decrypt_padded_mut::<Pkcs7>(&mut buffer).ok()?.len();
                buffer.truncate(length);
                Some(buffer)
            }
            Key::Gcm(key) => {
                let (nonce, sealed) = data.split_at_checked(NONCE)?;
                Aes256Gcm::new(key.into()).decrypt(nonce.into(), sealed).ok()
            }
        }
    }
}

/// The system's key, and the mark of what it sealed.
struct Sealer {
    tag: &'static str,
    key: Key,
}

/// Each system builds its own; the tests build all three.
#[allow(dead_code)]
impl Sealer {
    fn mac(password: &[u8]) -> Sealer {
        Sealer { tag: "v10", key: Key::derived(password, 1003) }
    }

    fn linux(password: &[u8]) -> Sealer {
        Sealer { tag: "v11", key: Key::derived(password, 1) }
    }

    fn windows(key: [u8; 32]) -> Sealer {
        Sealer { tag: "v10", key: Key::Gcm(key) }
    }

    fn seal(&self, clear: &str) -> Option<Vec<u8>> {
        Some([self.tag.as_bytes(), &self.key.encrypt(clear.as_bytes())?].concat())
    }

    fn open(&self, sealed: &[u8]) -> Option<String> {
        let clear = if let Some(data) = sealed.strip_prefix(self.tag.as_bytes()) {
            self.key.decrypt(data).or_else(|| self.empty_password(data))
        } else if self.tag == "v11" {
            // what Chromium sealed on a start where the keyring did not answer
            let data = sealed.strip_prefix(b"v10")?;
            Key::derived(b"peanuts", 1).decrypt(data).or_else(|| self.empty_password(data))
        } else {
            None
        };
        String::from_utf8(clear?).ok()
    }

    /// Chromium also tries an empty password, which a fault of some keyrings once gave it (crbug.com/40055416).
    fn empty_password(&self, data: &[u8]) -> Option<Vec<u8>> {
        match self.key {
            Key::Cbc(_) => Key::derived(b"", 1).decrypt(data),
            Key::Gcm(_) => None,
        }
    }
}

/// macOS: the entry Chromium keeps, made as Chromium makes it when there is none. A refusal or an error makes none.
/// Its account is the app's name with " Key" after it, which Electron adds to Chromium
/// (`feat_ensure_mas_builds_of_the_same_application_can_use_safestorage.patch`).
#[cfg(any(target_os = "macos", test))]
fn keychain(store: &rune::credentials::Credentials, app: &str) -> Option<Sealer> {
    let service = format!("{app} Safe Storage");
    let account = format!("{app} Key");
    let read = || store.read_account(&service, &account).ok();
    let found = match read()? {
        Some(found) => found,
        None => {
            // 16 random bytes in base64, as Chromium. The write would replace an entry made since the read, which
            // takes a second app starting for the first time at the same moment: this one runs once
            let mut random = [0; 16];
            OsRng.fill_bytes(&mut random);
            store.write_account(&service, &account, STANDARD.encode(random).as_bytes()).ok()?;
            read()??
        }
    };
    (!found.secret().is_empty()).then(|| Sealer::mac(found.secret()))
}

#[cfg(any(windows, test))]
type Dpapi = fn(&[u8]) -> Option<Vec<u8>>;

/// Windows: the key in the app's `Local State`, opened by DPAPI, made as Chromium makes it when the file has none.
/// A key that is there and does not open is never replaced: what it sealed would be lost for good.
#[cfg(any(windows, test))]
fn local_state(folder: &Path, protect: Dpapi, unprotect: Dpapi) -> Option<Sealer> {
    use std::io::{ErrorKind, Write};

    use serde_json::{Value, json};

    let file = folder.join("Local State");
    let mut state: Value = match std::fs::read(&file) {
        Ok(text) => serde_json::from_slice(&text).ok()?,
        Err(error) if error.kind() == ErrorKind::NotFound => json!({}),
        Err(_) => return None,
    };
    let crypt = state.as_object_mut()?.entry("os_crypt").or_insert_with(|| json!({})).as_object_mut()?;
    let key = match crypt.get("encrypted_key") {
        Some(written) => unprotect(STANDARD.decode(written.as_str()?).ok()?.strip_prefix(b"DPAPI")?)?,
        None => {
            let mut key = vec![0; 32];
            OsRng.fill_bytes(&mut key);
            let blob = [b"DPAPI".as_slice(), &protect(&key)?].concat();
            crypt.insert("encrypted_key".into(), STANDARD.encode(blob).into());
            // whole or not at all, and on the disk before anything is sealed with it
            std::fs::create_dir_all(folder).ok()?;
            let next = folder.join(format!("Local State.{}.tmp", std::process::id()));
            let mut written = std::fs::File::create(&next).ok()?;
            written.write_all(state.to_string().as_bytes()).ok()?;
            written.sync_all().ok()?;
            drop(written);
            std::fs::rename(&next, &file).ok()?;
            key
        }
    };
    Some(Sealer::windows(key.try_into().ok()?))
}

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct Blob {
        length: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(data: *const Blob, description: *const u16, entropy: *const Blob, reserved: *const c_void, prompt: *const c_void, flags: u32, out: *mut Blob) -> i32;
        fn CryptUnprotectData(
            data: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            out: *mut Blob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    pub fn protect(clear: &[u8]) -> Option<Vec<u8>> {
        // SAFETY: the input outlives the call, which only reads it; `taken` owns what it allocates
        taken(clear, |input, out| unsafe { CryptProtectData(input, null(), null(), null(), null(), 0, out) })
    }

    pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
        // SAFETY: as above, and no description is asked for
        taken(sealed, |input, out| unsafe { CryptUnprotectData(input, null_mut(), null(), null(), null(), 0, out) })
    }

    fn taken(data: &[u8], call: impl FnOnce(&Blob, &mut Blob) -> i32) -> Option<Vec<u8>> {
        let input = Blob { length: u32::try_from(data.len()).ok()?, data: data.as_ptr().cast_mut() };
        let mut out = Blob { length: 0, data: null_mut() };
        if call(&input, &mut out) == 0 {
            return None;
        }
        // SAFETY: the call succeeded, so `out` holds `length` bytes that are ours to free
        unsafe {
            let bytes = std::slice::from_raw_parts(out.data, out.length as usize).to_vec();
            LocalFree(out.data.cast());
            Some(bytes)
        }
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq)]
enum Keyring {
    /// The Secret Service (GNOME Keyring and the like).
    Secrets,
    /// KWallet, by its daemon's name.
    Wallet(&'static str),
}

/// Linux: the keyring Chromium picks from the desktop (`base::nix::GetDesktopEnvironment`). None on the desktops where
/// the installed app found no keyring and refused to keep keys.
#[cfg(any(target_os = "linux", test))]
fn keyring_of(env: impl Fn(&str) -> Option<String>) -> Option<Keyring> {
    use Keyring::{Secrets, Wallet};

    for desktop in env("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(str::trim) {
        match desktop {
            "Unity" | "Deepin" | "GNOME" | "X-Cinnamon" | "Pantheon" | "XFCE" | "UKUI" | "COSMIC" => return Some(Secrets),
            "KDE" => {
                return Some(Wallet(match env("KDE_SESSION_VERSION").as_deref() {
                    Some("5") => "kwalletd5",
                    Some("6") => "kwalletd6",
                    _ => "kwalletd",
                }));
            }
            "LXQt" => return None,
            _ => {}
        }
    }
    let kde4 = || env("KDE_SESSION_VERSION").map(|_| Wallet("kwalletd"));
    match env("DESKTOP_SESSION").unwrap_or_default().as_str() {
        "deepin" | "gnome" | "mate" | "ukui" | "xubuntu" => Some(Secrets),
        "kde4" | "kde-plasma" => Some(Wallet("kwalletd")),
        "kde" => kde4(),
        session if session.contains("xfce") => Some(Secrets),
        _ if env("GNOME_DESKTOP_SESSION_ID").is_some() => Some(Secrets),
        _ if env("KDE_FULL_SESSION").is_some() => kde4(),
        _ => None,
    }
}

/// The password in the keyring, under the names the installed app gave it, made as Chromium makes it when there is
/// none. Whatever fails gives nothing and writes nothing.
#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::time::Duration;

    use aes_gcm::aead::OsRng;
    use aes_gcm::aead::rand_core::RngCore;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use rune_dbus::{Connection, MatchRule, ObjectPath, Signature, Value};

    use super::Keyring;

    const DEST: &str = "org.freedesktop.secrets";
    const PATH: &str = "/org/freedesktop/secrets";
    const SERVICE: &str = "org.freedesktop.Secret.Service";
    const COLLECTION: &str = "org.freedesktop.Secret.Collection";
    const ITEM: &str = "org.freedesktop.Secret.Item";
    const PROMPT: &str = "org.freedesktop.Secret.Prompt";
    const WALLET: &str = "org.kde.KWallet";
    /// One round trip.
    const RPC: Duration = Duration::from_secs(25);
    /// A question the person answers, an unlock password.
    const ANSWER: Duration = Duration::from_secs(300);

    pub fn password(keyring: Keyring, app: &str) -> Option<Vec<u8>> {
        let bus = Connection::session_timeout(RPC).ok()?;
        let password = match keyring {
            Keyring::Secrets => secrets(&bus, app),
            Keyring::Wallet(daemon) => wallet(&bus, daemon, app),
        };
        bus.close();
        password.filter(|password| !password.is_empty())
    }

    fn new_password() -> String {
        let mut random = [0; 16];
        OsRng.fill_bytes(&mut random);
        STANDARD.encode(random)
    }

    fn secrets(bus: &Connection, app: &str) -> Option<Vec<u8>> {
        let mut collection: ObjectPath = bus.call(Some(DEST), PATH, Some(SERVICE), "ReadAlias", &("default",), RPC).ok()?;
        if collection.as_str() == "/" {
            let properties = HashMap::from([("org.freedesktop.Secret.Collection.Label", Value::from("Default Keyring"))]);
            let (made, prompt): (ObjectPath, ObjectPath) = bus.call(Some(DEST), PATH, Some(SERVICE), "CreateCollection", &(properties, "default"), RPC).ok()?;
            collection = match answer(bus, &prompt)? {
                Some(result) => ObjectPath::try_from(result).ok()?,
                None => made,
            };
        }
        unlock(bus, &collection)?;
        let (_, session): (Value, ObjectPath) = bus.call(Some(DEST), PATH, Some(SERVICE), "OpenSession", &("plain", Value::Str(String::new())), RPC).ok()?;
        let search = || -> Option<Vec<ObjectPath>> {
            let wanted = HashMap::from([("application", app)]);
            bus.call(Some(DEST), collection.as_str(), Some(COLLECTION), "SearchItems", &(wanted,), RPC).ok()
        };
        let mut items = search()?;
        if items.is_empty() {
            let attributes = Value::Dict(
                Signature::from_static("s"),
                Signature::from_static("s"),
                vec![(Value::from("application"), Value::from(app)), (Value::from("xdg:schema"), Value::from("chrome_libsecret_os_crypt_password_v2"))],
            );
            let properties =
                HashMap::from([("org.freedesktop.Secret.Item.Label", Value::from(format!("{app} Safe Storage").as_str())), ("org.freedesktop.Secret.Item.Attributes", attributes)]);
            let password = new_password();
            let secret = (&session, &[][..] as &[u8], password.as_bytes(), "text/plain");
            let (_, prompt): (ObjectPath, ObjectPath) =
                bus.call_with_options(Some(DEST), collection.as_str(), Some(COLLECTION), "CreateItem", &(properties, &secret, false), RPC, None, true).ok()?;
            answer(bus, &prompt)?;
            // what is stored, not what was sent
            items = search()?;
        }
        let item = items.first()?;
        unlock(bus, item)?;
        let ((_, _, password, _),): ((ObjectPath, Vec<u8>, Vec<u8>, String),) =
            bus.call_with_options(Some(DEST), item.as_str(), Some(ITEM), "GetSecret", &(&session,), RPC, None, true).ok()?;
        Some(password)
    }

    fn unlock(bus: &Connection, object: &ObjectPath) -> Option<()> {
        let (_, prompt): (Vec<ObjectPath>, ObjectPath) = bus.call(Some(DEST), PATH, Some(SERVICE), "Unlock", &(vec![object.clone()],), RPC).ok()?;
        answer(bus, &prompt).map(drop)
    }

    /// Shows the keyring's own question when there is one and waits for the person: its result, or nothing when
    /// there was no question. None when it was dismissed or never answered.
    fn answer(bus: &Connection, prompt: &ObjectPath) -> Option<Option<Value>> {
        if prompt.as_str() == "/" {
            return Some(None);
        }
        let completed = MatchRule::signal().sender(DEST).path(prompt.as_str()).interface(PROMPT).member("Completed");
        let heard = bus.subscribe(completed, RPC).ok()?;
        bus.call::<_, ()>(Some(DEST), prompt.as_str(), Some(PROMPT), "Prompt", &("",), RPC).ok()?;
        let (dismissed, result): (bool, Value) = bus.wait_signal(heard, Some(ANSWER), None).ok()?.decode_body().ok()?;
        (!dismissed).then_some(Some(result))
    }

    fn wallet(bus: &Connection, daemon: &str, app: &str) -> Option<Vec<u8>> {
        let (dest, path) = (format!("org.kde.{daemon}"), format!("/modules/{daemon}"));
        let (folder, key) = (format!("{app} Keys"), format!("{app} Safe Storage"));
        let dest = Some(dest.as_str());
        let enabled: bool = bus.call(dest, &path, Some(WALLET), "isEnabled", &(), RPC).ok()?;
        if !enabled {
            return None;
        }
        let name: String = bus.call(dest, &path, Some(WALLET), "networkWallet", &(), RPC).ok()?;
        let handle: i32 = bus.call(dest, &path, Some(WALLET), "open", &(name.as_str(), 0i64, app), ANSWER).ok()?;
        if handle < 0 {
            return None;
        }
        let there: bool = bus.call(dest, &path, Some(WALLET), "hasFolder", &(handle, folder.as_str(), app), RPC).ok()?;
        if !there {
            let made: bool = bus.call(dest, &path, Some(WALLET), "createFolder", &(handle, folder.as_str(), app), RPC).ok()?;
            if !made {
                return None;
            }
        }
        let there: bool = bus.call(dest, &path, Some(WALLET), "hasEntry", &(handle, folder.as_str(), key.as_str(), app), RPC).ok()?;
        if !there {
            let password = new_password();
            let code: i32 =
                bus.call_with_options(dest, &path, Some(WALLET), "writePassword", &(handle, folder.as_str(), key.as_str(), password.as_str(), app), RPC, None, true).ok()?;
            if code != 0 {
                return None;
            }
        }
        let password: String = bus.call_with_options(dest, &path, Some(WALLET), "readPassword", &(handle, folder.as_str(), key.as_str(), app), RPC, None, true).ok()?;
        Some(password.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rune::credentials::Credentials;

    use super::*;

    const KEY: &str = "sk-made-up-123";

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    // The vectors were made with another implementation (OpenSSL through Node) from Chromium's constants.
    const MAC: &str = "763130e5670f246fe3609170ec8df8ceb0ff99";
    const LINUX: &str = "76313166251f3b4a5b42f3250f70405937a631";
    const LINUX_NO_KEYRING: &str = "76313079153f4b5a4190719214e1d8aae0b367";
    const LINUX_EMPTY_PASSWORD: &str = "7631318fc9a37f3054f0f1da7755d9b0d8c604";
    const WINDOWS: &str = "76313009090909090909090909090954eea9f9df94a44cd512e609d4d971bfc2a40fa0a67e652ea832c77fa380";

    #[test]
    fn opens_and_writes_the_form_of_macos() {
        let sealer = Sealer::mac(b"made up password");
        assert_eq!(sealer.open(&bytes(MAC)).as_deref(), Some(KEY));
        assert_eq!(sealer.seal(KEY), Some(bytes(MAC)));
    }

    #[test]
    fn opens_and_writes_the_form_of_linux() {
        let sealer = Sealer::linux(b"made up secret");
        assert_eq!(sealer.open(&bytes(LINUX)).as_deref(), Some(KEY));
        assert_eq!(sealer.seal(KEY), Some(bytes(LINUX)));
        // what Chromium wrote when the keyring did not answer, and with its empty password
        assert_eq!(sealer.open(&bytes(LINUX_NO_KEYRING)).as_deref(), Some(KEY));
        assert_eq!(sealer.open(&bytes(LINUX_EMPTY_PASSWORD)).as_deref(), Some(KEY));
    }

    #[test]
    fn opens_and_writes_the_form_of_windows() {
        let sealer = Sealer::windows([7; 32]);
        assert_eq!(sealer.open(&bytes(WINDOWS)).as_deref(), Some(KEY));
        let (one, two) = (sealer.seal(KEY).unwrap(), sealer.seal(KEY).unwrap());
        assert_ne!(one, two, "a nonce of its own each time");
        assert_eq!(&one[..3], b"v10");
        assert_eq!(one.len(), bytes(WINDOWS).len());
        assert_eq!(sealer.open(&one).as_deref(), Some(KEY));
    }

    #[test]
    fn a_long_key_and_every_length_around_a_block_come_back() {
        let sealers = [Sealer::mac(b"a"), Sealer::linux(b"b"), Sealer::windows([1; 32])];
        for length in [1, 15, 16, 17, 32, 20_000] {
            let clear = "é".repeat(length);
            for sealer in &sealers {
                assert_eq!(sealer.open(&sealer.seal(&clear).unwrap()), Some(clear.clone()));
            }
        }
    }

    #[test]
    fn a_wrong_key_or_a_damaged_value_gives_nothing() {
        for (sealer, other, good) in [
            (Sealer::mac(b"made up password"), Sealer::mac(b"another"), bytes(MAC)),
            (Sealer::linux(b"made up secret"), Sealer::linux(b"another"), bytes(LINUX)),
            (Sealer::windows([7; 32]), Sealer::windows([8; 32]), bytes(WINDOWS)),
        ] {
            assert_eq!(other.open(&good), None);
            for cut in 0..good.len() {
                assert_eq!(sealer.open(&good[..cut]), None, "cut at {cut}");
            }
            let mut tagged = good.clone();
            tagged[1] = b'9';
            assert_eq!(sealer.open(&tagged), None);
            assert_eq!(sealer.open(KEY.as_bytes()), None, "a value in clear is no sealed value");
        }
    }

    #[test]
    fn the_keychain_entry_is_made_once_and_then_only_read() {
        let store = Credentials::memory();
        let sealed = keychain(&store, "acme").unwrap().seal(KEY).unwrap();
        let made = store.read_account("acme Safe Storage", "acme Key").unwrap().unwrap();
        // 16 random bytes in base64, as Chromium makes it
        assert_eq!(made.secret().len(), 24);
        assert_eq!(keychain(&store, "acme").unwrap().open(&sealed).as_deref(), Some(KEY));
        assert_eq!(store.read_account("acme Safe Storage", "acme Key").unwrap().unwrap().secret(), made.secret());
    }

    #[test]
    fn the_entry_the_installed_app_made_is_the_one_used() {
        let store = Credentials::memory();
        store.write_account("acme Safe Storage", "acme Key", b"made up password").unwrap();
        assert_eq!(keychain(&store, "acme").unwrap().open(&bytes(MAC)).as_deref(), Some(KEY));
        assert_eq!(store.read_account("acme Safe Storage", "acme Key").unwrap().unwrap().secret(), b"made up password");
    }

    #[test]
    fn an_empty_keychain_entry_is_left_as_it_is() {
        let store = Credentials::memory();
        store.write_account("acme Safe Storage", "acme Key", b"").unwrap();
        assert!(keychain(&store, "acme").is_none());
        assert_eq!(store.read_account("acme Safe Storage", "acme Key").unwrap().unwrap().secret(), b"");
    }

    // a stand-in for DPAPI: what it protects starts with a mark, and only that opens
    fn protect(clear: &[u8]) -> Option<Vec<u8>> {
        Some([b"user:".as_slice(), clear].concat())
    }

    fn unprotect(blob: &[u8]) -> Option<Vec<u8>> {
        blob.strip_prefix(b"user:").map(<[u8]>::to_vec)
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("atrium-keys-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_windows_key_of_the_installed_app_is_read_and_its_file_left_as_it_is() {
        let folder = folder("installed");
        // "DPAPI" + "user:" + 32 times 7, in base64
        let written = r#"{"os_crypt":{"encrypted_key":"RFBBUEl1c2VyOgcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH"},"other":1}"#;
        fs::write(folder.join("Local State"), written).unwrap();
        assert_eq!(local_state(&folder, protect, unprotect).unwrap().open(&bytes(WINDOWS)).as_deref(), Some(KEY));
        assert_eq!(fs::read_to_string(folder.join("Local State")).unwrap(), written);
    }

    #[test]
    fn a_new_windows_install_writes_its_key_where_the_old_app_reads_it() {
        for (name, before) in [("none", None), ("without", Some(r#"{"os_crypt":{"audit_enabled":true},"other":1}"#))] {
            let folder = folder(name).join("not there yet");
            if let Some(before) = before {
                fs::create_dir_all(&folder).unwrap();
                fs::write(folder.join("Local State"), before).unwrap();
            }
            let sealed = local_state(&folder, protect, unprotect).unwrap().seal(KEY).unwrap();
            assert_eq!(local_state(&folder, protect, unprotect).unwrap().open(&sealed).as_deref(), Some(KEY));
            let state: serde_json::Value = serde_json::from_str(&fs::read_to_string(folder.join("Local State")).unwrap()).unwrap();
            // "DPAPI" in base64
            assert!(state["os_crypt"]["encrypted_key"].as_str().unwrap().starts_with("RFBBUE"));
            if before.is_some() {
                assert_eq!(state["other"], 1);
                assert_eq!(state["os_crypt"]["audit_enabled"], true);
            }
        }
    }

    #[test]
    fn a_windows_key_that_cannot_be_opened_is_never_replaced() {
        // cut in the middle of the file, not base64, not DPAPI's, another user's, a key of the wrong length
        for (name, written) in [
            ("cut", r#"{"os_crypt":{"encry"#),
            ("list", "[1]"),
            ("base64", r#"{"os_crypt":{"encrypted_key":"***"}}"#),
            ("unmarked", r#"{"os_crypt":{"encrypted_key":"dXNlcjo="}}"#),
            ("stranger", r#"{"os_crypt":{"encrypted_key":"RFBBUElzdHJhbmdlcg=="}}"#),
            ("short", r#"{"os_crypt":{"encrypted_key":"RFBBUEl1c2VyOgc="}}"#),
            ("number", r#"{"os_crypt":{"encrypted_key":5}}"#),
        ] {
            let folder = folder(name);
            fs::write(folder.join("Local State"), written).unwrap();
            assert!(local_state(&folder, protect, unprotect).is_none(), "{name}");
            assert_eq!(fs::read_to_string(folder.join("Local State")).unwrap(), written, "{name}");
        }
    }

    #[test]
    fn the_keyring_is_the_one_of_the_desktop_and_none_where_the_installed_app_had_none() {
        let of = |pairs: &'static [(&str, &str)]| keyring_of(move |name| pairs.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string()));
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]), Some(Keyring::Secrets));
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "X-Cinnamon")]), Some(Keyring::Secrets));
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "XFCE")]), Some(Keyring::Secrets));
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "KDE"), ("KDE_SESSION_VERSION", "6")]), Some(Keyring::Wallet("kwalletd6")));
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "KDE"), ("KDE_SESSION_VERSION", "5")]), Some(Keyring::Wallet("kwalletd5")));
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "KDE")]), Some(Keyring::Wallet("kwalletd")));
        assert_eq!(of(&[("DESKTOP_SESSION", "mate")]), Some(Keyring::Secrets));
        assert_eq!(of(&[("DESKTOP_SESSION", "xubuntu")]), Some(Keyring::Secrets));
        assert_eq!(of(&[("DESKTOP_SESSION", "kde-plasma")]), Some(Keyring::Wallet("kwalletd")));
        assert_eq!(of(&[("GNOME_DESKTOP_SESSION_ID", "1")]), Some(Keyring::Secrets));
        assert_eq!(of(&[("KDE_FULL_SESSION", "true"), ("KDE_SESSION_VERSION", "5")]), Some(Keyring::Wallet("kwalletd")));
        // Chromium writes in clear on these, so the installed app refused to keep keys
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "LXQt")]), None);
        assert_eq!(of(&[("XDG_CURRENT_DESKTOP", "sway")]), None);
        assert_eq!(of(&[("DESKTOP_SESSION", "kde")]), None);
    }

    #[test]
    fn there_is_no_vault_where_the_system_gives_no_key() {
        // an entry that gives nothing, as a refused one does
        let store = Credentials::memory();
        store.write_account("acme Safe Storage", "acme Key", b"").unwrap();
        assert_eq!(storage_of(keychain(&store, "acme").as_ref()), None);
        // a Windows key that does not open
        let folder = folder("no-vault");
        fs::write(folder.join("Local State"), r#"{"os_crypt":{"encrypted_key":"RFBBUElzdHJhbmdlcg=="}}"#).unwrap();
        assert_eq!(storage_of(local_state(&folder, protect, unprotect).as_ref()), None);
        assert!(storage_of(Some(&Sealer::mac(b"made up password"))).is_some());
    }

    #[test]
    fn a_test_never_reaches_the_entry_of_the_installed_app() {
        assert_eq!(APP, "open-space-test");
        #[cfg(target_os = "macos")]
        {
            // nor the Keychain at all, even run alone
            assert!(!store().is_persistent(), "the real Keychain");
            assert_eq!(open(&seal(KEY).unwrap()).as_deref(), Some(KEY));
            assert_eq!(storage(), Some("keychain"));
        }
    }
}
