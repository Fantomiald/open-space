//! A vault with a cipher anyone can read, for the tests here and above.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use shared::types::Secret;

use super::*;

pub fn entry(name: &str, value: &str) -> SecretEntry {
    SecretEntry { name: name.to_owned(), value: secret(value), scope: None }
}

pub fn secret(value: &str) -> Secret {
    Secret::from(value.to_owned())
}

pub fn pairs(entries: &[SecretEntry]) -> Vec<(&str, &str)> {
    entries.iter().map(|entry| (entry.name.as_str(), entry.value.expose())).collect()
}

/// Stands for safeStorage: a value it seals is not readable as is, one it was not given cannot be opened.
pub(super) struct Base64Cipher;
impl Cipher for Base64Cipher {
    fn seal(&self, text: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
        Box::pin(async move { Ok(format!("sealed:{}", STANDARD.encode(text.expose()))) })
    }
    fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
        let opened = sealed.iter().map(|each| each.strip_prefix("sealed:").and_then(|rest| STANDARD.decode(rest).ok()).map(|bytes| secret(&String::from_utf8(bytes).unwrap())));
        let opened = opened.collect();
        Box::pin(async move { opened })
    }
}

/// What the vault told the log.
pub(super) type Told = Rc<RefCell<Vec<String>>>;

pub(super) async fn open_as(file: &Path, cipher: Rc<dyn Cipher>, now: Rc<Cell<i64>>) -> (Rc<Vault>, Told) {
    let told = Told::default();
    let heard = told.clone();
    let vault = Vault::open(file, cipher, KeysStorage::Keychain, Box::new(move || now.get()), Box::new(move |message| heard.borrow_mut().push(message.to_owned()))).await;
    (vault, told)
}

pub async fn open(file: &Path) -> Rc<Vault> {
    open_as(file, Rc::new(Base64Cipher), Rc::default()).await.0
}

pub fn all() -> VaultScope {
    VaultScope::All
}

pub fn project(path: &str) -> VaultScope {
    VaultScope::Project { path: path.to_owned() }
}
