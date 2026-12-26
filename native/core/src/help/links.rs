//! The links a message may hold, and the copied text that keeps their addresses (`src/lib/links.ts`).

/// The only links shown as links, and written out on copy: web pages and email addresses.
const SAFE: [&str; 3] = ["http://", "https://", "mailto:"];

/// The address after its safe scheme, when it has one.
fn after_scheme(address: &str) -> Option<&str> {
    SAFE.iter().find_map(|scheme| {
        let start = address.get(..scheme.len())?;
        start.eq_ignore_ascii_case(scheme).then(|| &address[scheme.len()..])
    })
}

pub fn is_safe_url(address: &str) -> bool {
    after_scheme(address).is_some()
}

/// A link a selection takes in, in the page's order.
#[derive(Debug, Clone, Copy)]
pub struct Link<'a> {
    /// The link's text the selection takes: all of it, or the part a selection cut.
    pub text: &'a str,
    pub href: &'a str,
    /// All of the link's text, when the selection cut it.
    pub label: Option<&'a str>,
    /// The selected text between the previous link (or the start) and this one, as it is shown.
    pub before: &'a str,
}

/// A bare address shown as a link (`https://…`, `www.…`, an email) already says where it goes.
fn shows_its_address(label: &str, href: &str) -> bool {
    let bare = |address: &str| {
        let address = address.trim();
        let address = after_scheme(address).unwrap_or(address);
        address.strip_suffix('/').unwrap_or(address).to_lowercase()
    };
    bare(label) == bare(href)
}

/// The plain text of a copy with its links written as Markdown, `[text](address)`, so the addresses survive a paste.
/// Each link is looked for after the previous one, past the same words written before it in the selection, so repeated
/// texts map to the right link. A link whose text is its address, one that is not http(s) or mailto, and one whose text
/// is not found stay as they are.
pub fn with_links(plain: &str, links: &[Link]) -> String {
    let mut copied = String::new();
    let mut from = 0;
    for link in links {
        let text = link.text.trim();
        if text.is_empty() {
            continue;
        }
        let skip = link.before.matches(text).count();
        let rest = &plain[from..];
        let Some(found) = rest.match_indices(text).nth(skip).map(|(at, _)| at).or_else(|| rest.find(text)) else { continue };
        let at = from + found;
        copied.push_str(&plain[from..at]);
        if is_safe_url(link.href) && !shows_its_address(link.label.unwrap_or(text), link.href) {
            let escaped = text.replace('[', "\\[").replace(']', "\\]");
            copied.push_str(&format!("[{escaped}]({})", link.href));
        } else {
            copied.push_str(text);
        }
        from = at + text.len();
    }
    copied.push_str(&plain[from..]);
    copied
}
