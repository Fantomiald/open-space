use std::fs;
use std::io;
use std::path::Path;

use shared::types::Secret;

use super::{create_secret, is_secret, read_or_create_secret, stored_secret};
use crate::base::stored_file::write_whole;
use crate::keys::vault::Cipher;

pub const SECRET_FILE: &str = "secret";
pub const SEALED_FILE: &str = "secret.sealed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    Sealed,
    File,
    Refused,
    Apart,
    Closed,
    ClosedBesideFile,
}

pub enum Keeper<'a> {
    App(Option<&'a dyn Cipher>),
    Alone,
}

async fn opened(cipher: &dyn Cipher, sealed: &Path) -> Option<Secret> {
    let text = fs::read_to_string(sealed).ok()?;
    cipher.open(vec![text.trim().to_owned()]).await.into_iter().next().flatten().filter(|secret| is_secret(secret.expose()))
}

async fn seal(cipher: &dyn Cipher, secret: &Secret, sealed: &Path) -> Result<(), String> {
    let text = cipher.seal(secret.clone()).await?;
    write_whole(sealed, &format!("{text}\n")).and_then(|()| fs::OpenOptions::new().write(true).open(sealed)?.sync_all()).map_err(|error| error.to_string())?;
    match opened(cipher, sealed).await {
        Some(back) if back == *secret => Ok(()),
        _ => Err("it does not open again".to_owned()),
    }
}

pub async fn keep_secret(data_dir: &Path, keeper: Keeper<'_>) -> io::Result<(Secret, Kept)> {
    let (file, sealed) = (data_dir.join(SECRET_FILE), data_dir.join(SEALED_FILE));
    let was_sealed = fs::symlink_metadata(&sealed).is_ok();
    let cipher = match keeper {
        Keeper::Alone => return Ok((read_or_create_secret(&file)?, if was_sealed { Kept::Apart } else { Kept::File })),
        Keeper::App(cipher) => cipher,
    };
    if was_sealed {
        let own = match cipher {
            Some(cipher) => opened(cipher, &sealed).await,
            None => None,
        };
        let left = stored_secret(&file);
        return Ok(match (own, left) {
            (Some(own), Some(left)) if left == own => (own, only_sealed(&file)),
            (Some(own), _) => (own, Kept::Sealed),
            (None, Some(left)) => (left, Kept::ClosedBesideFile),
            (None, None) => (create_secret(), Kept::Closed),
        });
    }
    let secret = read_or_create_secret(&file)?;
    let Some(cipher) = cipher else { return Ok((secret, Kept::File)) };
    if seal(cipher, &secret, &sealed).await.is_err() {
        let _ = fs::remove_file(&sealed);
        return Ok((secret, Kept::Refused));
    }
    Ok((secret, only_sealed(&file)))
}

fn only_sealed(file: &Path) -> Kept {
    if fs::remove_file(file).is_ok() { Kept::Sealed } else { Kept::Refused }
}

#[cfg(test)]
mod tests;
