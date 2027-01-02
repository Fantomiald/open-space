//! The files a page a session sent loads from beside it: kept with it, or it would show without its style, its scripts
//! and its pictures. Only what the page (or a style or script of it) names, inside its own folder, of a kind a page
//! loads: a page can send what it reads to the web.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::paths::{is_within, real_path};
use crate::base::net::decode_uri_component;

const MAX_FILES: usize = 200;
const MAX_TOTAL_BYTES: u64 = 50 << 20;
/// A page or a script bigger than this is not read for what it names.
const MAX_READ_BYTES: u64 = 5 << 20;
const LOADED: [&str; 24] = [
    "css", "js", "mjs", "json", "csv", "wasm", "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "ico", "woff", "woff2", "ttf", "otf", "mp4", "webm", "mov", "mp3", "wav", "m4a",
];
/// Those that name others in turn.
const NAMING: [&str; 3] = ["css", "js", "mjs"];
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:\b(?:src|href|poster)\s*=\s*|\burl\(\s*|\bimport\s*\(?\s*|\bfrom\s*|\bfetch\(\s*)(?:"([^"\n]+)"|'([^'\n]+)'|`([^`$\n]+)`|([^\s"'`>)]+))"#)
        .expect("a fixed pattern")
});

fn extension(path: &Path) -> String {
    path.extension().map(|end| end.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// `name` from `folder`, both inside the page's folder; None when it climbs out, is hidden, or is an address.
fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let name = name.split(['?', '#']).next().filter(|name| !name.is_empty() && !name.starts_with('/') && !name.contains([':', '\\']))?;
    let mut path = folder.to_owned();
    for part in Path::new(&decode_uri_component(name)?).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::Normal(part) if !part.to_string_lossy().starts_with('.') => path.push(part),
            _ => return None,
        }
    }
    Some(path)
}

/// Each with the path the page names it by.
pub fn page_files(page: &Path) -> Vec<(String, PathBuf)> {
    let Some(root) = page.parent().and_then(|folder| real_path(folder).ok()) else { return vec![] };
    let (mut found, mut seen, mut total) = (vec![], HashSet::new(), 0);
    let mut left = VecDeque::from([(page.to_owned(), PathBuf::new())]);
    while let Some((file, folder)) = left.pop_front() {
        if fs::metadata(&file).map_or(true, |about| about.len() > MAX_READ_BYTES) {
            continue;
        }
        let Ok(bytes) = fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        for named in NAMED.captures_iter(&*text).map_while(Result::ok) {
            let Some(name) = (1..=4).find_map(|group| named.get(group)) else { continue };
            // a script names what it fetches from the page, and what it imports from itself
            for from in [folder.as_path(), Path::new("")] {
                let Some(path) = inside(from, name.as_str()).filter(|path| LOADED.contains(&extension(path).as_str())) else { continue };
                if seen.contains(&path) {
                    break;
                }
                let Some(real) = real_path(&root.join(&path)).ok().filter(|real| is_within(&root, real)) else { continue };
                let Some(about) = fs::metadata(&real).ok().filter(fs::Metadata::is_file) else { continue };
                if found.len() == MAX_FILES || total + about.len() > MAX_TOTAL_BYTES {
                    return found;
                }
                total += about.len();
                if NAMING.contains(&extension(&path).as_str()) {
                    left.push_back((real.clone(), path.parent().unwrap_or(Path::new("")).to_owned()));
                }
                let published = path.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                seen.insert(path);
                found.push((published, real));
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::page_files;
    use crate::files::guard::paths::tests::{link, put, temporary};

    #[test]
    fn a_page_keeps_what_it_loads_from_its_folder_and_nothing_else() {
        let (_base, base) = temporary();
        let site = base.join("site");
        put(
            site.join("index.html"),
            r#"<link rel="stylesheet" href="css/app.css?v=2"><script type=module src=./js/app.js></script><img src='my%20shot.png'>
            <img src="../secret.png"><img src="https://example.com/a.png"><img src="/etc/a.png"><a href="notes.txt">n</a><img src=".hidden/a.png"><img src="out.png"><img src="gone.png">"#,
        );
        put(site.join("css/app.css"), "@import 'base.css'; body { background: url(../back.webp) }");
        put(site.join("css/base.css"), "@import 'app.css';");
        put(site.join("js/app.js"), "import { a } from './part.js'; fetch('data.json');");
        for file in ["js/part.js", "data.json", "back.webp", "my shot.png", "notes.txt", ".hidden/a.png", "unused.css"] {
            put(site.join(file), "x");
        }
        put(base.join("secret.png"), "private");
        link(base.join("secret.png"), site.join("out.png"));
        let mut names: Vec<String> = page_files(&site.join("index.html")).into_iter().map(|(name, _)| name).collect();
        names.sort_unstable();
        assert_eq!(names, ["back.webp", "css/app.css", "css/base.css", "data.json", "js/app.js", "js/part.js", "my shot.png"]);
        put(site.join("alone.html"), "<h1>alone</h1>");
        assert!(page_files(&site.join("alone.html")).is_empty());
    }
}
