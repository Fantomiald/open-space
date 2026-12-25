//! shared/tools.ts and tool-logos.ts, as far as a message and the settings are checked against them: the names, the
//! addresses and the pictures of the Tools page.

use serde_json::Value;
use url::Url;

use super::js;

/// The tools of the catalogue that have a server to add; GitHub goes through `gh`.
pub const ADDABLE_TOOLS: [&str; 12] = ["sentry", "vercel", "supabase", "cloudflare", "gitlab", "linear", "atlassian", "notion", "figma", "airtable", "posthog", "stripe"];

/// The shipped logos (public/tools).
pub const TOOL_LOGOS: [&str; 273] = [
    "airtable", "atlassian", "cloudflare", "figma", "github", "gitlab", "linear", "notion", "posthog", "sentry", "stripe", "supabase", "vercel", "algolia", "amplitude", "appium", "asana", "bitbucket", "brave", "circleci", "clickup", "datadog", "discord", "docker", "elasticsearch", "expo", "firebase", "gmail", "googleanalytics", "googlecalendar", "googlechrome", "googledrive", "googletagmanager", "grafana", "growthbook", "hubspot", "huggingface", "intercom", "jenkins", "kubernetes", "miro", "mixpanel", "mongodb", "mysql", "n8n", "neon", "netlify", "obsidian", "paypal", "perplexity", "playwright", "postgresql", "prisma", "puppeteer", "railway", "redis", "resend", "revenuecat", "sanity", "scrapegraph", "shopify", "slack", "snowflake", "sonarqube", "telegram", "todoist", "trello", "webflow", "wordpress", "zapier", "1password", "admob", "adyen", "ahrefs", "airbnb", "android", "anthropic", "apify", "apollographql", "apple", "appstore", "argo", "arxiv", "astro", "attio", "auth0", "aws", "axiom", "azure", "betterstack", "bigquery", "blender", "bluesky", "box", "brevo", "browserbase", "browserstack", "bugsnag", "buildkite", "cal", "calendly", "canva", "chroma", "chromatic", "claude", "clerk", "clickhouse", "cockroachdb", "coda", "codecov", "cohere", "coinbase", "contentful", "context7", "convex", "crowdin", "cypress", "databricks", "dbt", "deepl", "deepseek", "digitalocean", "directus", "docusign", "dropbox", "drupal", "duckdb", "duckduckgo", "dynatrace", "elevenlabs", "exa", "excalidraw", "facebook", "fal", "firecrawl", "flutter", "fly", "forgejo", "framer", "gemini", "ghost", "git", "gitbook", "gitea", "godot", "google", "googleads", "googlecloud", "googledocs", "googlemaps", "googlemeet", "googleplay", "googlesearchconsole", "googlesheets", "googleslides", "googletasks", "gumroad", "hasura", "heroku", "homeassistant", "ifttt", "insomnia", "instagram", "jetbrains", "jfrog", "jina", "kafka", "keycloak", "langchain", "laravel", "launchdarkly", "lemonsqueezy", "linkedin", "looker", "loom", "mailchimp", "mailgun", "make", "mapbox", "mariadb", "meta", "metabase", "microsoft", "milvus", "mintlify", "mistral", "monday", "neo4j", "newrelic", "nextjs", "npm", "okta", "ollama", "onedrive", "openai", "openrouter", "openstreetmap", "opentelemetry", "optimizely", "outlook", "paddle", "pagerduty", "payload", "pinecone", "planetscale", "plausible", "postman", "powerbi", "prestashop", "prometheus", "pulumi", "python", "qdrant", "quickbooks", "rabbitmq", "raycast", "readthedocs", "reddit", "render", "replicate", "rollbar", "salesforce", "segment", "selenium", "semrush", "sendgrid", "shadcn", "sharepoint", "similarweb", "sketch", "smithery", "snyk", "sourcegraph", "splunk", "spotify", "sqlite", "square", "squarespace", "storybook", "strapi", "strava", "surveymonkey", "svelte", "swagger", "swift", "tableau", "tailwindcss", "tavily", "teams", "terraform", "threads", "tiktok", "turso", "twilio", "twitch", "typeform", "unity", "unrealengine", "upstash", "vault", "weaviate", "whatsapp", "wikipedia", "wise", "wix", "woocommerce", "workos", "x", "xcode", "xero", "youtube", "zendesk", "zoom",
];

/// What a runner that turned a tool off uses of it.
pub const NO_CONNECTION: &str = "off";
const MAX_SERVER_URL: usize = 500;
const MAX_LABEL: usize = 40;
const MAX_PICTURE: usize = 60_000;

/// What names an MCP server, as Claude Code takes it: `^[A-Za-z0-9_-]{1,64}$`.
pub fn is_server_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The address of a server the user adds: http(s), without a user name, a password nor a fragment; None for any other.
pub fn server_url(value: &Value) -> Option<String> {
    let text = value.as_str().filter(|text| js::len(text) <= MAX_SERVER_URL)?;
    let text = js::trim(text);
    if text.contains(js::is_space) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    let web = matches!(url.scheme(), "https" | "http") && url.host_str().is_some_and(|host| !host.is_empty());
    let bare = url.username().is_empty() && url.password().is_none() && url.fragment().is_none_or(str::is_empty);
    (web && bare).then(|| url.into())
}

/// `^[a-f0-9]{16}$`
pub fn is_connection_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// A name the user gives a connection, on one line.
pub fn clean_label(value: &str) -> String {
    let words: Vec<&str> = value.split(js::is_space).filter(|word| !word.is_empty()).collect();
    js::cut(&words.join(" "), MAX_LABEL)
}

/// A picture the user gives a server: written as is in the page's markup, so nothing but base64 gets through.
pub fn is_logo_picture(value: &str) -> bool {
    let Some(data) = value.strip_prefix("data:image/png;base64,").filter(|_| value.len() <= MAX_PICTURE) else { return false };
    let body = data.trim_end_matches('=');
    data.len() - body.len() <= 2 && !body.is_empty() && body.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')
}
