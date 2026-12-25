//! The logos of the tools: those the app ships (public/tools), recognised without asking any service, and the pictures
//! the user gives their own servers (shared/tool-logos.ts).

use std::collections::BTreeMap;

use ureq::http::Uri;

/// The shipped logos, each with its mention's tint; none for a logo without a colour of its own.
pub const TOOL_LOGOS: [(&str, Option<&str>); 70] = [
    ("airtable", Some("#fcb400")),
    ("atlassian", Some("#5b9bff")),
    ("cloudflare", Some("#f6a04d")),
    ("figma", Some("#ff8a65")),
    ("github", None),
    ("gitlab", Some("#fc7a3c")),
    ("linear", Some("#7c86f0")),
    ("notion", Some("var(--color-text-muted)")),
    ("posthog", Some("#f9bd2b")),
    ("sentry", Some("#b07cf5")),
    ("stripe", Some("#8f89ff")),
    ("supabase", Some("#3ecf8e")),
    ("vercel", None),
    ("algolia", Some("#003dff")),
    ("amplitude", Some("#377fc1")),
    ("appium", Some("#ee376d")),
    ("asana", Some("#f06a6a")),
    ("bitbucket", Some("#0052cc")),
    ("brave", Some("#fb542b")),
    ("circleci", None),
    ("clickup", Some("#7b68ee")),
    ("datadog", None),
    ("discord", Some("#5865f2")),
    ("docker", Some("#6172ff")),
    ("elasticsearch", None),
    ("expo", None),
    ("firebase", Some("#dd2c00")),
    ("gmail", Some("#ea4335")),
    ("googleanalytics", Some("#e37400")),
    ("googlecalendar", Some("#4285f4")),
    ("googlechrome", Some("#4285f4")),
    ("googledrive", Some("#4285f4")),
    ("googletagmanager", Some("#246fdb")),
    ("grafana", Some("#f46800")),
    ("growthbook", Some("#029dd1")),
    ("hubspot", Some("#ff7a59")),
    ("huggingface", Some("#ffd21e")),
    ("intercom", Some("#6afdef")),
    ("jenkins", Some("#d24939")),
    ("kubernetes", Some("#326ce5")),
    ("miro", None),
    ("mixpanel", Some("#7856ff")),
    ("mongodb", Some("#47a248")),
    ("mysql", Some("#4479a1")),
    ("n8n", Some("#ff91ac")),
    ("neon", Some("#34d59a")),
    ("netlify", None),
    ("obsidian", Some("#7c3aed")),
    ("paypal", None),
    ("perplexity", Some("#1fb8cd")),
    ("playwright", Some("#2ead33")),
    ("postgresql", Some("#4169e1")),
    ("prisma", None),
    ("puppeteer", Some("#40b5a4")),
    ("railway", None),
    ("redis", Some("#ff4438")),
    ("resend", None),
    ("revenuecat", Some("#f2545b")),
    ("sanity", None),
    ("scrapegraph", Some("#a87ff8")),
    ("shopify", Some("#7ab55c")),
    ("slack", Some("#e01e5a")),
    ("snowflake", Some("#29b5e8")),
    ("sonarqube", Some("#499cd2")),
    ("telegram", Some("#26a5e4")),
    ("todoist", Some("#e44332")),
    ("trello", Some("#0052cc")),
    ("webflow", Some("#146ef5")),
    ("wordpress", Some("#21759b")),
    ("zapier", Some("#ff4f00")),
];

const OTHER_NAMES: [(&str, &str); 7] = [
    ("jira", "atlassian"),
    ("confluence", "atlassian"),
    ("sonar", "sonarqube"),
    ("sonarcloud", "sonarqube"),
    ("postgres", "postgresql"),
    ("mongo", "mongodb"),
    ("gtm", "googletagmanager"),
];

/// The side of a picture the user gives, in pixels.
pub const LOGO_SIDE: u32 = 96;
const MAX_PICTURE: usize = 60_000;

fn logo_named(word: &str) -> Option<&'static str> {
    let name = OTHER_NAMES.iter().find(|(other, _)| *other == word).map_or(word, |(_, name)| *name);
    TOOL_LOGOS.iter().find(|(id, _)| *id == name).map(|(id, _)| *id)
}

/// The shipped logo of a server the user added, by its address's site, else by its name.
pub fn known_logo(name: &str, url: Option<&str>) -> Option<&'static str> {
    let host = url.and_then(|url| url.parse::<Uri>().ok()).and_then(|url| url.host().map(str::to_lowercase));
    let site = host.as_deref().and_then(|host| host.rsplit('.').nth(1));
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).collect();
    let whole = words.concat();
    site.into_iter().chain([whole.as_str()]).chain(words).find_map(logo_named)
}

/// A small PNG written as a data address: nothing but base64 gets through.
pub fn is_logo_picture(value: &str) -> bool {
    let Some(data) = value.strip_prefix("data:image/png;base64,") else { return false };
    let plain = data.trim_end_matches('=');
    value.len() <= MAX_PICTURE && data.len() - plain.len() <= 2 && !plain.is_empty() && plain.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

/// The logo a tool shows: its own in the catalogue, else the picture chosen for it, else the one recognised.
pub fn logo_of<'a>(name: &str, tool: Option<&'a str>, logo: Option<&'a str>, chosen: Option<&'a BTreeMap<String, String>>) -> Option<&'a str> {
    tool.or_else(|| chosen.and_then(|chosen| chosen.get(name).map(String::as_str))).or(logo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ahead::page_root;

    const PICTURE: &str = "data:image/png;base64,iVBORw0KGgo=";

    /// recognises a server by its address or its name
    #[test]
    fn recognises_a_server() {
        assert_eq!(known_logo("rc", Some("https://mcp.revenuecat.ai/mcp")), Some("revenuecat"));
        assert_eq!(known_logo("growthbook", None), Some("growthbook"));
        assert_eq!(known_logo("appium-mcp", None), Some("appium"));
        assert_eq!(known_logo("google-analytics", None), Some("googleanalytics"));
        assert_eq!(known_logo("constructor", Some("not an address")), None);
        assert_eq!(known_logo("my-db", Some("http://127.0.0.1:3000/mcp")), None);
    }

    /// shows the picture chosen before the one recognised
    #[test]
    fn shows_the_picture_chosen() {
        let chosen = |name: &str| [(name.to_owned(), PICTURE.to_owned())].into();
        assert_eq!(logo_of("rc", None, Some("revenuecat"), None), Some("revenuecat"));
        assert_eq!(logo_of("rc", None, Some("revenuecat"), Some(&chosen("rc"))), Some(PICTURE));
        assert_eq!(logo_of("constructor", None, None, Some(&Default::default())), None);
        assert_eq!(logo_of("linear", Some("linear"), None, Some(&chosen("linear"))), Some("linear"));
    }

    /// takes nothing but a small PNG
    #[test]
    fn takes_nothing_but_a_small_png() {
        assert!(is_logo_picture(PICTURE));
        let big = format!("data:image/png;base64,{}", "A".repeat(60_000));
        for bad in ["https://example.com/a.png", "data:image/svg+xml;base64,AAAA", &format!("{PICTURE}\"); x"), &big] {
            assert!(!is_logo_picture(bad), "{bad:.60}");
        }
    }

    /// ships each one, without a script nor an outside address
    #[test]
    fn ships_each_one() {
        let unsafe_svg = crate::rules::js::regex(r#"(?i)<script|\son\w+=|href="(?!#)"#);
        for (id, _) in TOOL_LOGOS {
            let file = page_root().join(format!("public/tools/{id}.svg"));
            let svg = std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{id}: {error}"));
            assert!(!unsafe_svg.is_match(&svg).unwrap(), "{id}");
        }
    }
}
