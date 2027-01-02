//! The mods Snowkite ships (dist/mod-catalog): installed as copies the user may change, brought up to date.

use std::fs;
use std::io;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use shared::accounts::mods::{cut_mod_name, is_logo_file, is_mod_id, mod_id_for, read_catalog_mod};
use shared::accounts::tools::is_logo_picture;
use shared::types::{CatalogMod, ModEnvValue, ModInfo, SecretEntry};

use super::page::{LOGO_FILE, copy_folder, is_preview, page_print, shipped, unlink};
use super::{Mods, make_private};
use crate::base::json::{self, Json, Value};
use crate::base::stored_file::write_whole;
use crate::files::guard::paths::resolve_inside;

const PICTURE_START: &str = "data:image/png;base64,";
/// past the largest picture a logo may be (`is_logo_picture`), a file is not read
const MAX_LOGO_BYTES: u64 = 512 * 1024;

/// A logo as the pages take it: a shipped one by its name, a PNG of the mod's folder as a picture.
pub(super) fn logo_in(folder: &Path, logo: Option<String>) -> Option<String> {
    let logo = logo?;
    if !is_logo_file(&logo) {
        return Some(logo);
    }
    let file = resolve_inside(folder, &logo).filter(|file| fs::metadata(file).is_ok_and(|info| info.is_file() && info.len() <= MAX_LOGO_BYTES))?;
    let picture = format!("{PICTURE_START}{}", STANDARD.encode(fs::read(file).ok()?));
    is_logo_picture(&picture).then_some(picture)
}

/// The logo to write in mod.json once `wanted` was asked (None: left as `before`), its file written when it is a picture.
pub(super) fn keep_logo(folder: &Path, before: Option<String>, wanted: Option<&Option<String>>) -> io::Result<Option<String>> {
    let Some(wanted) = wanted else { return Ok(before) };
    let Some(wanted) = wanted else { return Ok(None) };
    if Some(wanted) == logo_in(folder, before.clone()).as_ref() {
        return Ok(before);
    }
    if !is_logo_picture(wanted) {
        return Ok(Some(wanted.clone()));
    }
    let bytes = wanted.get(PICTURE_START.len()..).and_then(|data| STANDARD.decode(data).ok());
    let Some(bytes) = bytes else { return Ok(before) };
    let file = folder.join(LOGO_FILE);
    unlink(&file)?;
    fs::write(file, bytes)?;
    Ok(Some(LOGO_FILE.to_owned()))
}

fn write_manifest(folder: &Path, manifest: &Json) -> io::Result<()> {
    write_whole(&folder.join("mod.json"), &format!("{}\n", json::stringify_pretty(manifest)))
}

/// A mod's mod.json as written, empty when it does not read.
fn manifest_in(folder: &Path) -> Json {
    let raw = fs::read(folder.join("mod.json")).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes)));
    raw.and_then(|raw| raw.as_object().cloned()).unwrap_or_default()
}

/// What a mod of the catalogue says of its service, as the installed copy's mod.json takes it.
fn say_connection(manifest: &mut Json, entry: &CatalogMod, english: bool) {
    if let Some(connection) = &entry.connection {
        manifest.insert("connection".to_owned(), connection.as_str().into());
    }
    if entry.env.is_empty() {
        return;
    }
    let needs: Vec<Value> = entry
        .env
        .iter()
        .map(|need| {
            let mut said = Json::new();
            said.insert("name".to_owned(), need.name.as_str().into());
            if let Some(url) = &need.url {
                said.insert("url".to_owned(), url.as_str().into());
            }
            if let Some(example) = &need.example {
                said.insert("example".to_owned(), example.as_str().into());
            }
            if need.plain {
                said.insert("plain".to_owned(), true.into());
            }
            said.insert("label".to_owned(), if english { need.label.en.as_str() } else { need.label.fr.as_str() }.into());
            said.into()
        })
        .collect();
    manifest.insert("env".to_owned(), needs.into());
}

impl Mods {
    /// The mods Snowkite ships, by id: every folder of the catalogue whose mod.json reads.
    pub fn catalog(&self) -> Vec<CatalogMod> {
        let Some(folder) = &self.options.catalog_dir else { return Vec::new() };
        let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
        let mut ids: Vec<String> = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).filter(|name| is_mod_id(name)).collect();
        ids.sort();
        ids.iter()
            .filter_map(|id| {
                let text = fs::read(folder.join(id).join("mod.json")).ok()?;
                read_catalog_mod(&json::parse(&String::from_utf8_lossy(&text))?, id)
            })
            .collect()
    }

    /// The files of a mod of the catalogue but its mod.json, which the installed copy has one of its own, and the pictures
    /// of it the Mods page shows.
    fn copy_page(&self, entry: &str, own: &Path) -> io::Result<()> {
        let source = self.options.catalog_dir.as_deref().and_then(|catalog| resolve_inside(catalog, entry));
        let source = source.ok_or_else(|| io::Error::other(format!("mod {entry} is not in the catalogue")))?;
        copy_folder(&source, own, &|name| name != "mod.json" && !is_preview(name))
    }

    /// Writes where the installed copy came from, with the print of its page, and what it says of its service.
    fn say_origin(manifest: &mut Json, own: &Path, entry: &CatalogMod) -> io::Result<()> {
        manifest.insert("catalog".to_owned(), serde_json::json!({ "id": entry.id, "version": entry.version, "page": page_print(own)? }));
        write_manifest(own, manifest)
    }

    /// Installs a mod of the catalogue: a copy of its page in a folder of the user's mods, named and described in
    /// `language`. The one already installed from it when there is one, unless `another` is asked for (a second company's
    /// Sentry), whose name ends with it when it is not empty; None when the catalogue has no such mod.
    pub fn install(&self, id: &str, language: &str, another: Option<&str>) -> io::Result<Option<ModInfo>> {
        let Some(entry) = self.catalog().into_iter().find(|each| each.id == id) else { return Ok(None) };
        let mut copies: Vec<ModInfo> = self.list().into_iter().filter(|each| each.manifest.catalog.as_ref().is_some_and(|from| from.id == entry.id)).collect();
        if !copies.is_empty() && another.is_none() {
            return Ok(Some(copies.swap_remove(0)));
        }
        let folder = &self.options.folder;
        let taken = fs::read_dir(folder)?.map(|each| each.map(|each| each.file_name().to_string_lossy().into_owned())).collect::<io::Result<Vec<_>>>()?;
        let made = mod_id_for(&entry.id.replace('-', " "), &taken);
        let english = language == "en";
        let called = if english { &entry.name.en } else { &entry.name.fr };
        let name = match another {
            Some(suffix) if !copies.is_empty() => {
                let suffix = if suffix.is_empty() { (copies.len() + 1).to_string() } else { suffix.to_owned() };
                cut_mod_name(&format!("{called} {suffix}"))
            }
            _ => called.clone(),
        };
        let own = folder.join(&made);
        self.forget_files(|known| known != made)?;
        make_private(&own, false)?;
        let description = if english { &entry.description.en } else { &entry.description.fr };
        let mut manifest = Json::new();
        for (key, value) in [
            ("name", Value::from(name)),
            ("description", Value::from(description.as_str())),
            ("icon", Value::from(entry.icon.as_str())),
            ("width", serde_json::to_value(entry.width)?),
            ("height", serde_json::to_value(entry.height)?),
            ("refresh", serde_json::to_value(entry.refresh)?),
            ("draft", Value::Bool(false)),
        ] {
            manifest.insert(key.to_owned(), value);
        }
        say_connection(&mut manifest, &entry, english);
        if let Err(error) = self.copy_page(&entry.id, &own).and_then(|()| Self::say_origin(&mut manifest, &own, &entry)) {
            fs::remove_dir_all(&own)?;
            return Err(error);
        }
        self.announce();
        let mod_ = self.list().into_iter().find(|each| each.id == made);
        if let Some(mod_) = &mod_ {
            self.write_address(mod_);
        }
        Ok(mod_)
    }

    /// Brings a mod installed from the catalogue to the catalogue's version: its page is replaced, what it saved and what
    /// the user set (name, icon, pace, variables) stay. False when there is nothing newer.
    pub fn update(&self, id: &str, language: &str) -> io::Result<bool> {
        let Some(mod_) = self.list().into_iter().find(|each| each.id == id) else { return Ok(false) };
        let Some(origin) = mod_.manifest.catalog else { return Ok(false) };
        let Some(entry) = self.catalog().into_iter().find(|each| each.id == origin.id && each.version.0 > origin.version.0) else { return Ok(false) };
        let own = Path::new(&mod_.folder);
        self.copy_page(&entry.id, own)?;
        let mut manifest = manifest_in(own);
        say_connection(&mut manifest, &entry, language == "en");
        Self::say_origin(&mut manifest, own, &entry)?;
        self.announce();
        Ok(true)
    }

    /// Brings up to date the mods of the catalogue whose page is as it was installed.
    pub fn update_untouched(&self, language: &str) {
        for mod_ in self.list() {
            let Some(origin) = &mod_.manifest.catalog else { continue };
            let own = Path::new(&mod_.folder);
            let untouched = page_print(own).map(|now| match manifest_in(own).get("catalog").and_then(|catalog| catalog.get("page")).and_then(Value::as_str) {
                Some(page) => page == now,
                None => shipped(&origin.id).contains(&now.as_str()),
            });
            let updated = untouched.and_then(|untouched| if untouched { self.update(&mod_.id, language) } else { Ok(false) });
            if let Err(error) = updated {
                self.log(&format!("cannot update mod {}: {error}", mod_.id));
            }
        }
    }

    /// The user connects a mod to its service: keeps the variables given among those it asks for.
    pub fn connect(&self, id: &str, given: &[ModEnvValue]) -> io::Result<()> {
        let Some(mod_) = self.list().into_iter().find(|each| each.id == id && each.manifest.connection.is_some()) else { return Ok(()) };
        let asked = given.iter().filter(|each| !each.value.expose().is_empty() && mod_.manifest.env.iter().any(|need| need.name == each.name));
        let asked: Vec<SecretEntry> = asked.map(|each| SecretEntry { name: each.name.clone(), value: each.value.clone(), scope: None }).collect();
        self.options.keys.set(id, &asked)?;
        self.forget_last(id);
        self.announce();
        Ok(())
    }

    /// Ends it: the variables its service asked for are forgotten, the others stay.
    pub fn disconnect(&self, id: &str) -> io::Result<()> {
        let Some(mod_) = self.list().into_iter().find(|each| each.id == id && each.manifest.connection.is_some()) else { return Ok(()) };
        for need in mod_.manifest.env.iter().filter(|need| mod_.env_set.contains(&need.name)) {
            self.options.keys.drop_keys(id, Some(&need.name))?;
        }
        self.forget_last(id);
        self.announce();
        Ok(())
    }
}
