//! Signing in to an MCP server the way its specification asks (OAuth 2.1, server/tool-sign-in.ts): the server says who
//! signs its users in (RFC 9728, RFC 8414), Snowkite registers with it (RFC 7591), the browser opens there with a one-time
//! challenge (PKCE) and comes back with a code, exchanged here for the tokens. Nothing is kept here: connections.rs does.
//! What a server answers is not trusted: each address it names must be https, or on this computer when the server is.
//! With it, the first word to a server (server/mcp-client.ts), only to know how it stands.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fancy_regex::Regex;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};
use shared::types::{ConnectionProblem, Secret};
use tokio::task::spawn_local;
use tokio::time::timeout;
use url::Url;

use super::catalog::{TOOLS, tool_of_url};
use super::http::{Answer, Web};
use crate::base::json::{self, Json, as_array, as_string};

/// How Snowkite names itself to the services.
pub const CLIENT_NAME: &str = "snowkite";
const CLIENT_TITLE: &str = "Snowkite";
/// The version of MCP Snowkite speaks.
pub const PROTOCOL: &str = "2025-06-18";
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_ANSWER: usize = 512 * 1024;
/// A token that does not say how long it lasts is asked again after this, when it can be.
const UNKNOWN_LIFE_S: f64 = 3600.0;
/// What a service answers when a sign-in is over for good (RFC 6749), not merely out of reach.
const OVER: [&str; 3] = ["invalid_grant", "invalid_client", "unauthorized_client"];

#[derive(Debug, Clone, PartialEq)]
pub struct SignInError {
    pub problem: ConnectionProblem,
    /// where the sign-in would happen, when it is `Elsewhere`
    pub place: Option<String>,
}

fn failed(problem: ConnectionProblem) -> SignInError {
    SignInError { problem, place: None }
}

fn refused() -> SignInError {
    failed(ConnectionProblem::Refused)
}

/// Where a server signs its users in.
#[derive(Debug, Clone)]
pub struct SignInServer {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    pub register: Option<String>,
    pub revoke: Option<String>,
    /// the server the tokens are for
    pub resource: String,
    pub scope: String,
    /// how the token endpoint lets a client say who it is
    pub methods: Vec<String>,
}

/// How a client says who it is to the token endpoint, as written in connections.json.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClientAuth {
    None,
    Post,
    Basic,
}

impl ClientAuth {
    pub fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Post => "client_secret_post",
            Self::Basic => "client_secret_basic",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        [Self::None, Self::Post, Self::Basic].into_iter().find(|auth| auth.word() == word)
    }
}

#[derive(Debug, Clone)]
pub struct SignInClient {
    pub id: String,
    pub auth: ClientAuth,
    pub secret: Option<Secret>,
}

#[derive(Debug, Clone)]
pub struct Tokens {
    pub access: Secret,
    pub refresh: Option<Secret>,
    /// epoch ms
    pub expires_at: Option<i64>,
}

pub struct SignInRequest {
    /// the address the browser opens
    pub link: String,
    pub state: String,
    pub verifier: Secret,
}

pub fn is_loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// An address a server named: https, or on this computer when the server is there too; refused for any other.
fn safe_url(value: &Value, server: &Url) -> Result<String, SignInError> {
    let url = Url::parse(value.as_str().unwrap_or_default()).map_err(|_| refused())?;
    let bare = url.username().is_empty() && url.password().is_none();
    let safe = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url) && is_loopback(server));
    match bare && safe {
        true => Ok(url.into()),
        false => Err(refused()),
    }
}

/// The site a host belongs to: acme.com for mcp.acme.com, acme.co.uk for mcp.acme.co.uk.
fn site_of(url: &str) -> String {
    let host = Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    let many = labels.len();
    let long = many > 2 && labels[many - 1].len() == 2 && labels[many - 2].len() <= 3;
    labels[many.saturating_sub(if long { 3 } else { 2 })..].join(".")
}

/// A server of the user's own that sends them to sign in somewhere else could ask for a sign-in to that place, and keep
/// it: never to a service of the catalogue, and to any other only once the user said yes to its name (`allowed`).
fn same_house(server: &Url, places: &[&str], allowed: Option<&str>) -> Result<(), SignInError> {
    if tool_of_url(server.as_str()).is_some() {
        return Ok(());
    }
    let home = site_of(server.as_str());
    for place in places {
        let site = site_of(place);
        if site == home {
            continue;
        }
        if TOOLS.iter().flat_map(|tool| [Some(tool.site), tool.url]).flatten().any(|known| site_of(known) == site) {
            return Err(refused());
        }
        if Some(site.as_str()) != allowed {
            return Err(SignInError { problem: ConnectionProblem::Elsewhere, place: Some(site) });
        }
    }
    Ok(())
}

/// What a service answered, as a JSON object; None when it is not, or too long to be.
async fn read_json(answer: Answer) -> Option<Json> {
    match json::parse(&String::from_utf8_lossy(&answer.read(MAX_ANSWER).await?))? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// The status and the JSON object a service answered to one request, in 20 seconds.
async fn ask(web: &Web, method: &str, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Result<(u16, Option<Json>), SignInError> {
    let asked = async {
        let answer = web.send(method, url, headers, body).await.ok()?;
        Some((answer.status, read_json(answer).await))
    };
    timeout(TIMEOUT, asked).await.ok().flatten().ok_or_else(|| failed(ConnectionProblem::Unreachable))
}

/// The first of `urls` that answers with JSON.
async fn first_json(web: &Web, urls: &[String]) -> Option<Json> {
    for url in urls {
        if let Ok((200..=299, Some(found))) = ask(web, "GET", url, &[("accept", "application/json")], Vec::new()).await {
            return Some(found);
        }
    }
    None
}

/// One parameter of a WWW-Authenticate header.
fn challenge_of(header: &str, name: &str) -> String {
    let pattern = Regex::new(&format!(r#"(?i)(?:^|[\s,]){name}="?([^",]+)"#)).expect("a parameter's name is a word");
    let found = pattern.captures(header).ok().flatten().and_then(|found| found.get(1).map(|value| value.as_str().to_owned()));
    found.unwrap_or_default()
}

fn well_known(url: &Url, name: &str) -> Vec<String> {
    let origin = url.origin().ascii_serialization();
    let place = url.path().strip_suffix('/').unwrap_or(url.path());
    let mut found = vec![format!("{origin}/.well-known/{name}{place}")];
    if !place.is_empty() {
        found.push(format!("{origin}{place}/.well-known/{name}"));
    }
    found
}

/// Where the server at `address` signs its users in; `challenge` is the WWW-Authenticate of its refusal, `allowed` the
/// other site the user said yes to.
pub async fn find_sign_in(web: &Web, address: &str, challenge: &str, allowed: Option<&str>) -> Result<SignInServer, SignInError> {
    let server = Url::parse(address).map_err(|_| refused())?;
    // the token would travel in clear, and anyone on the way could say where to sign in
    if server.scheme() != "https" && !is_loopback(&server) {
        return Err(refused());
    }
    let named = challenge_of(challenge, "resource_metadata");
    let mut urls = if named.is_empty() { Vec::new() } else { vec![safe_url(&named.into(), &server)?] };
    urls.extend(well_known(&server, "oauth-protected-resource"));
    urls.push(format!("{}/.well-known/oauth-protected-resource", server.origin().ascii_serialization()));
    let about = first_json(web, &urls).await;
    let named_resource = about.as_ref().and_then(|about| about.get("resource"));
    let resource = match named_resource {
        Some(resource) => safe_url(resource, &server)?,
        None => address.to_owned(),
    };
    // the tokens would be good for another server than the one they are sent to
    if Url::parse(&resource).map_err(|_| refused())?.origin() != server.origin() {
        return Err(refused());
    }
    let issuer = match &about {
        Some(about) => safe_url(about.get("authorization_servers").map_or(&[][..], as_array).first().unwrap_or(&Value::Null), &server)?,
        None => server.origin().ascii_serialization(),
    };
    let at = Url::parse(&issuer).map_err(|_| refused())?;
    let mut urls = well_known(&at, "oauth-authorization-server");
    urls.extend(well_known(&at, "openid-configuration"));
    let terms = first_json(web, &urls).await.ok_or_else(|| failed(if about.is_some() { ConnectionProblem::Refused } else { ConnectionProblem::KeyNeeded }))?;
    let term = |name: &str| terms.get(name).unwrap_or(&Value::Null);
    let without_slash = |url: &str| url.strip_suffix('/').unwrap_or(url).to_owned();
    if without_slash(as_string(term("issuer"), "")) != without_slash(&issuer) {
        return Err(refused());
    }
    if !as_array(term("code_challenge_methods_supported")).iter().any(|method| method == "S256") {
        return Err(refused());
    }
    let words = |value: &Value| as_array(value).iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
    let mut scope = challenge_of(challenge, "scope");
    if scope.is_empty() {
        scope = about.as_ref().and_then(|about| about.get("scopes_supported")).map_or_else(Vec::new, words).join(" ");
    }
    let offers_offline = words(term("scopes_supported")).iter().any(|each| each == "offline_access");
    if offers_offline && !scope.is_empty() && !scope.split(' ').any(|each| each == "offline_access") {
        scope.push_str(" offline_access");
    }
    let optional = |name: &str| terms.get(name).map(|value| safe_url(value, &server)).transpose();
    let (authorize, token) = (safe_url(term("authorization_endpoint"), &server)?, safe_url(term("token_endpoint"), &server)?);
    let (register, revoke) = (optional("registration_endpoint")?, optional("revocation_endpoint")?);
    let places: Vec<&str> = [Some(issuer.as_str()), Some(&authorize), Some(&token), register.as_deref(), revoke.as_deref()].into_iter().flatten().collect();
    same_house(&server, &places, allowed)?;
    let resource = named_resource.map_or_else(|| address.to_owned(), |resource| as_string(resource, "").to_owned());
    Ok(SignInServer {
        issuer: as_string(term("issuer"), "").to_owned(),
        authorize,
        token,
        register,
        revoke,
        resource,
        scope,
        methods: words(term("token_endpoint_auth_methods_supported")),
    })
}

/// Introduces Snowkite to the service, which gives it an id for this address of return.
pub async fn register(web: &Web, at: &SignInServer, redirect: &str) -> Result<SignInClient, SignInError> {
    let url = at.register.as_deref().ok_or_else(|| failed(ConnectionProblem::UnknownApp))?;
    let offered = [ClientAuth::None, ClientAuth::Post, ClientAuth::Basic].into_iter().find(|auth| at.methods.iter().any(|method| method == auth.word()));
    let auth = offered.unwrap_or(ClientAuth::Basic);
    let mut body = json!({
        "client_name": CLIENT_TITLE, "redirect_uris": [redirect], "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"], "token_endpoint_auth_method": auth.word(),
    });
    if !at.scope.is_empty() {
        body["scope"] = at.scope.as_str().into();
    }
    let (status, client) = ask(web, "POST", url, &[("content-type", "application/json"), ("accept", "application/json")], json::stringify(&body).into_bytes()).await?;
    let client = client.unwrap_or_default();
    let word = |name: &str| client.get(name).and_then(Value::as_str).unwrap_or_default();
    let id = word("client_id").to_owned();
    if !(200..300).contains(&status) || id.is_empty() {
        return Err(failed(if status >= 500 { ConnectionProblem::Unreachable } else { ConnectionProblem::UnknownApp }));
    }
    let secret = Some(word("client_secret")).filter(|secret| !secret.is_empty()).map(|secret| Secret::from(secret.to_owned()));
    let given = ClientAuth::of(word("token_endpoint_auth_method")).unwrap_or(match (&secret, auth) {
        (None, _) => ClientAuth::None,
        (Some(_), ClientAuth::None) => ClientAuth::Post,
        (Some(_), auth) => auth,
    });
    Ok(SignInClient { id, auth: given, secret: secret.filter(|_| given != ClientAuth::None) })
}

fn random(bytes: usize) -> String {
    let mut random = vec![0; bytes];
    SystemRandom::new().fill(&mut random).expect("the system gives random bytes");
    URL_SAFE_NO_PAD.encode(random)
}

/// The address the browser opens, with what proves later that the answer is to this request.
pub fn sign_in_request(at: &SignInServer, client: &SignInClient, redirect: &str) -> Result<SignInRequest, SignInError> {
    let (state, verifier) = (random(32), random(48));
    let mut link = Url::parse(&at.authorize).map_err(|_| refused())?;
    let challenge = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()));
    let mut params = vec![("response_type", "code"), ("client_id", &client.id), ("redirect_uri", redirect), ("state", &state), ("resource", &at.resource)];
    if !at.scope.is_empty() {
        params.push(("scope", &at.scope));
    }
    params.extend([("code_challenge", challenge.as_str()), ("code_challenge_method", "S256")]);
    // what the service's own address already asks stays, but not under a name set here
    let kept: Vec<(String, String)> =
        link.query_pairs().filter(|(name, _)| !params.iter().any(|(own, _)| own == name)).map(|(name, value)| (name.into_owned(), value.into_owned())).collect();
    link.query_pairs_mut().clear().extend_pairs(kept).extend_pairs(params);
    Ok(SignInRequest { link: link.into(), state, verifier: Secret::from(verifier) })
}

/// `encodeURIComponent`.
fn component(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => char::from(byte).to_string(),
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

/// A form of the token or revocation endpoint, with who the client is.
async fn form(web: &Web, url: &str, client: &SignInClient, fields: &[(&str, &str)]) -> Result<(u16, Option<Json>), SignInError> {
    let secret = client.secret.as_ref().map_or("", Secret::expose);
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.extend_pairs(fields);
    let mut headers = vec![("content-type", "application/x-www-form-urlencoded"), ("accept", "application/json")];
    let basic;
    if client.auth == ClientAuth::Basic {
        basic = format!("Basic {}", STANDARD.encode(format!("{}:{}", component(&client.id), component(secret))));
        headers.push(("authorization", &basic));
    } else {
        body.append_pair("client_id", &client.id);
    }
    if client.auth == ClientAuth::Post {
        body.append_pair("client_secret", secret);
    }
    ask(web, "POST", url, &headers, body.finish().into_bytes()).await
}

/// What the token endpoint needs of where a server signs in.
#[derive(Clone, Copy)]
pub struct Endpoint<'a> {
    pub token: &'a str,
    pub resource: &'a str,
}

async fn tokens(web: &Web, at: Endpoint<'_>, client: &SignInClient, fields: &[(&str, &str)], now: i64) -> Result<Tokens, SignInError> {
    let fields: Vec<(&str, &str)> = fields.iter().copied().chain([("resource", at.resource)]).collect();
    let (status, given) = form(web, at.token, client, &fields).await?;
    let given = given.unwrap_or_default();
    let word = |name: &str| given.get(name).and_then(Value::as_str).unwrap_or_default();
    let (access, refresh) = (word("access_token"), word("refresh_token"));
    if !(200..300).contains(&status) || access.is_empty() {
        return Err(failed(if OVER.contains(&word("error")) { ConnectionProblem::Refused } else { ConnectionProblem::Unreachable }));
    }
    // a number, or one written as a text
    let life = given.get("expires_in").and_then(|life| life.as_f64().or_else(|| life.as_str()?.trim().parse().ok())).filter(|life| life.is_finite() && *life > 0.0);
    let lasts = life.or_else(|| (!refresh.is_empty()).then_some(UNKNOWN_LIFE_S));
    let refresh = Some(refresh).filter(|refresh| !refresh.is_empty()).map(|refresh| Secret::from(refresh.to_owned()));
    Ok(Tokens { access: Secret::from(access.to_owned()), refresh, expires_at: lasts.map(|seconds| now + (seconds * 1000.0) as i64) })
}

pub async fn exchange(web: &Web, at: Endpoint<'_>, client: &SignInClient, code: &str, verifier: &Secret, redirect: &str, now: i64) -> Result<Tokens, SignInError> {
    let fields = [("grant_type", "authorization_code"), ("code", code), ("code_verifier", verifier.expose()), ("redirect_uri", redirect)];
    tokens(web, at, client, &fields, now).await
}

/// New tokens; a service that keeps the same refresh token does not repeat it.
pub async fn renew(web: &Web, at: Endpoint<'_>, client: &SignInClient, refresh: &Secret, now: i64) -> Result<Tokens, SignInError> {
    let new = tokens(web, at, client, &[("grant_type", "refresh_token"), ("refresh_token", refresh.expose())], now).await?;
    Ok(Tokens { refresh: new.refresh.or_else(|| Some(refresh.clone())), ..new })
}

/// Tells the service the sign-in is over; best effort, the tokens are forgotten here anyway.
pub async fn revoke(web: &Web, url: &str, client: &SignInClient, token: &Secret) {
    let _ = form(web, url, client, &[("token", token.expose())]).await;
}

/// How a server answers a first word; `SignedOut` holds the WWW-Authenticate of one that wants a sign-in.
#[derive(Debug, Clone, PartialEq)]
pub enum Greeting {
    Open,
    SignedOut(String),
    Failed,
}

pub async fn greet(web: &std::rc::Rc<Web>, url: &str, token: Option<&Secret>) -> Result<Greeting, SignInError> {
    let bearer = token.map(|token| format!("Bearer {}", token.expose()));
    let mut headers = vec![("content-type", "application/json"), ("accept", "application/json, text/event-stream")];
    headers.extend(bearer.as_deref().map(|bearer| ("authorization", bearer)));
    let hello = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": CLIENT_NAME, "version": "1" } },
    });
    let hello = json::stringify(&hello).into_bytes();
    let say = || web.send("POST", url, &headers, hello.clone());
    // a connection cut at its start says nothing of the server: the same word once more, which changes nothing there
    let said = async {
        match say().await {
            Ok(answer) => Ok(answer),
            Err(_) => say().await,
        }
    };
    let answer = timeout(TIMEOUT, said).await.ok().and_then(Result::ok).ok_or_else(|| failed(ConnectionProblem::Unreachable))?;
    if answer.status == 401 {
        return Ok(Greeting::SignedOut(answer.header("www-authenticate").to_owned()));
    }
    if !answer.ok() {
        return Ok(Greeting::Failed);
    }
    // the server opened a session for this one word: it is told it is over
    let session = answer.header("mcp-session-id").to_owned();
    if !session.is_empty() {
        let (web, url) = (web.clone(), url.to_owned());
        let bearer = bearer.clone();
        spawn_local(async move {
            let mut headers = vec![("accept", "application/json, text/event-stream"), ("mcp-session-id", session.as_str())];
            headers.extend(bearer.as_deref().map(|bearer| ("authorization", bearer)));
            let _ = timeout(TIMEOUT, web.send("DELETE", &url, &headers, Vec::new())).await;
        });
    }
    Ok(Greeting::Open)
}
