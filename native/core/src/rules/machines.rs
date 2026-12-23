//! shared/machines.ts: the other computers running Atrium that this one drives, and the only kind of address one is
//! reached at, its Tailscale name over https.

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;

use super::js;
use crate::protocol::Secret;

/// How many machines at once.
pub const MAX_MACHINES: usize = 1;

/// 8 characters this computer draws for a machine: the prefix of every id of its sessions and terminals.
pub fn is_machine_id(id: &str) -> bool {
    id.len() == 8 && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// The machine whose prefix an id carries (`<machine>_<id>`); none for one of this computer, which never has one.
pub fn machine_of(id: &str) -> Option<&str> {
    id.split_once('_').map(|(machine, _)| machine).filter(|machine| is_machine_id(machine))
}

/// The machine a message names, by its `machine` field or an id with a machine's prefix; none when all of it is this
/// computer's. `message`: as it was received.
pub fn named_machine(message: &Value) -> Option<String> {
    if let Some(machine) = message.get("machine") {
        return machine.as_str().map(str::to_owned);
    }
    let ids = ["sessionId", "terminalId", "questionId"].into_iter().filter_map(|key| message.get(key));
    let sessions = message.get("sessions").and_then(Value::as_array).into_iter().flatten();
    ids.chain(sessions).filter_map(Value::as_str).find_map(machine_of).map(str::to_owned)
}

/// The types of what a page sends on its own: nothing is said when its machine is away.
pub const QUIET: [&str; 5] = ["seen", "log", "browserInput", "terminalResize", "terminalDetach"];

/// `https://<name>.ts.net` as typed, or none: no port, user, path, query nor fragment. Read as `new URL` reads it, and
/// stricter where that would rewrite the name (a `%`, a letter outside ASCII, a path of dots): those are refused.
pub fn machine_address(raw: &str) -> Option<String> {
    // a name under ts.net: no IP address, no other domain
    static HOST: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+ts\.net$"));
    // what `new URL` drops: controls and spaces around, tabs and line ends anywhere
    let typed: String = raw.trim_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let (scheme, rest) = typed.split_once(':')?;
    let rest = rest.trim_start_matches(['/', '\\']);
    let rest = rest.strip_suffix(['/', '\\']).unwrap_or(rest);
    let rest = rest.strip_prefix('@').unwrap_or(rest);
    // the port of the scheme is no port
    let host = rest.strip_suffix(":443").or_else(|| rest.strip_suffix(':')).unwrap_or(rest).to_ascii_lowercase();
    (scheme.eq_ignore_ascii_case("https") && HOST.is_match(&host).unwrap_or(false)).then(|| format!("https://{host}"))
}

/// An offer to link a machine: where it is, and the code that proves it was read from its screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferLink {
    pub address: String,
    pub id: String,
    pub code: Secret,
}

/// The link a machine prints (`https://<name>.ts.net/computer#<id>.<code>`).
pub fn parse_offer_link(raw: &str) -> Option<OfferLink> {
    let (page, offer) = js::trim(raw).split_once('#')?;
    let address = machine_address(page.strip_suffix("/computer")?)?;
    let (id, code) = offer.split_once('.')?;
    let drawn = |part: &str, length| part.len() == length && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    (drawn(id, 12) && drawn(code, 43)).then(|| OfferLink { address, id: id.to_owned(), code: Secret::from(code.to_owned()) })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ID: &str = "aaaaaaaaaaaa";

    fn code() -> String {
        "c".repeat(43)
    }

    /// is its Tailscale name over https, and nothing else
    #[test]
    fn is_the_tailscale_name_over_https() {
        assert_eq!(machine_address("https://box.tail1234.ts.net").as_deref(), Some("https://box.tail1234.ts.net"));
        assert_eq!(machine_address("https://BOX.ts.net/").as_deref(), Some("https://box.ts.net"));
        for refused in [
            "http://box.tail1234.ts.net",
            "https://100.101.102.103",
            "https://[fd7a::1]",
            "https://127.0.0.1",
            "https://example.com",
            "https://ts.net",
            "https://box.ts.net.example.com",
            "https://box.ts.net:8443",
            "https://user@box.ts.net",
            "https://box.ts.net/computer",
            "https://box.ts.net?x=1",
            "box.ts.net",
            "",
            "https://box.ts.net#x",
            "https://box.ts.net?",
        ] {
            assert_eq!(machine_address(refused), None, "{refused}");
        }
    }

    /// What `new URL` makes of these, checked with node.
    #[test]
    fn reads_an_address_as_a_url_is_read() {
        for typed in [
            "HTTPS://box.ts.net",
            "https://box.ts.net:443",
            "https://box.ts.net:443/",
            "https://box.ts.net:",
            "https:box.ts.net",
            "https:\\\\box.ts.net\\",
            " https://bo\nx.ts.net\t",
        ] {
            assert_eq!(machine_address(typed).as_deref(), Some("https://box.ts.net"), "{typed:?}");
        }
        for refused in ["https://box%2ets.net", "https://caf\u{e9}.ts.net", "https://box.ts.net//", "https://box.ts.net:0443x", "https://a:b@box.ts.net", "ftp://box.ts.net"] {
            assert_eq!(machine_address(refused), None, "{refused:?}");
        }
    }

    /// comes with the offer in the link the machine printed
    #[test]
    fn reads_the_offer_in_the_link() {
        let code = code();
        let read = parse_offer_link(&format!(" https://box.tail1234.ts.net/computer#{ID}.{code}\n")).expect("an offer");
        assert_eq!((read.address.as_str(), read.id.as_str(), read.code.as_str()), ("https://box.tail1234.ts.net", ID, code.as_str()));
        assert!(!format!("{read:?}").contains(&code), "the code is a secret");
        for refused in [
            format!("http://box.ts.net/computer#{ID}.{code}"),
            format!("https://example.com/computer#{ID}.{code}"),
            format!("https://10.0.0.1/computer#{ID}.{code}"),
            format!("https://box.ts.net/link#{ID}.{code}"),
            format!("https://box.ts.net/computer#{ID}"),
            format!("https://box.ts.net/computer#{ID}.{code}.more"),
            format!("https://box.ts.net/computer#{ID}.{code}#x"),
            "https://box.ts.net/computer".to_owned(),
        ] {
            assert!(parse_offer_link(&refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn finds_the_machine_a_message_names() {
        assert_eq!(machine_of("ab12cd34_session"), Some("ab12cd34"));
        assert_eq!((machine_of("ab12cd3_x"), machine_of("session"), machine_of("AB12CD34_x")), (None, None, None));
        let named = |message: Value| named_machine(&message);
        assert_eq!(named(json!({ "t": "create", "machine": "ab12cd34" })), Some("ab12cd34".to_owned()));
        assert_eq!(named(json!({ "t": "send", "sessionId": "ab12cd34_s" })), Some("ab12cd34".to_owned()));
        assert_eq!(named(json!({ "t": "x", "sessionId": "s", "sessions": ["s2", "ab12cd34_s"] })), Some("ab12cd34".to_owned()));
        assert_eq!(named(json!({ "t": "x", "terminalId": "ab12cd34_t" })), Some("ab12cd34".to_owned()));
        assert_eq!(named(json!({ "t": "x", "questionId": "ab12cd34_q" })), Some("ab12cd34".to_owned()));
        assert_eq!(named(json!({ "t": "send", "sessionId": "s" })), None);
        assert!(QUIET.contains(&"browserInput") && !QUIET.contains(&"send"));
    }
}
