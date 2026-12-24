//! The mods port, under <mod>.localhost: /mods/<key>/<mod>/<file>, a file of that mod's folder, to its page (no cookie:
//! the key, in the address the page was given, lets it in), asked again each time since its session changes it;
//! /mod-kit/<file>, the kit every mod loads.

use hyper::StatusCode;
use hyper::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS};
use shared::accounts::mods::{PHONE_MODS_PORT, is_mod_id};

use super::served::{self, SVG_CSP, mod_csp};
use super::{Call, Handled, Server, decode_uri_component, reply};
use crate::files::guard::paths::resolve_inside;
use crate::web::security::{phone_mods_host, secrets_match};

/// Where a mod's page is served: <mod>.localhost and the port (any *.localhost reaches the loopback).
fn named(host: &str) -> Option<(&str, u16)> {
    let (name, port) = host.split_once(".localhost:")?;
    let digits = !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit());
    (is_mod_id(name) && digits).then(|| Some((name, port.parse().ok()?))).flatten()
}

impl Server {
    pub(super) async fn serve_mod(&self, call: &Call) -> Handled {
        let not_found = || Ok(reply::empty(StatusCode::NOT_FOUND));
        let host = call.header(HOST).unwrap_or_default().to_ascii_lowercase();
        let named = named(&host);
        // on the phone (tailscale serve), all mods share <name>:8443 and the path alone names the mod
        let on_phone = self.policy(|policy| phone_mods_host(policy, &host, PHONE_MODS_PORT).is_some());
        let (Some(mods), Some(url), "GET" | "HEAD") = (&self.options.mods, &call.url, call.method()) else { return not_found() };
        if !on_phone && named.is_none_or(|(_, port)| port != mods.port()) {
            return not_found();
        }
        let Some(parts) = url.path().split('/').skip(1).map(decode_uri_component).collect::<Option<Vec<_>>>() else {
            return Ok(reply::empty(StatusCode::BAD_REQUEST));
        };
        if parts.first().is_some_and(|first| first == "mod-kit") {
            let Some(file) = resolve_inside(&mods.kit_dir(), &parts[1..].join("/")).filter(|file| file.is_file()) else { return not_found() };
            return Ok(served::file(&file, vec![(CACHE_CONTROL, "no-cache".to_owned())]).await?);
        }
        let [root, key, id, rest @ ..] = parts.as_slice() else { return not_found() };
        let allowed = root == "mods" && (on_phone || named.is_some_and(|(name, _)| name == id)) && is_mod_id(id) && secrets_match(mods.key(id).expose(), Some(key));
        let Some(file) = allowed.then(|| mods.file(id, &rest.join("/"))).flatten() else { return not_found() };
        if file.extension().is_some_and(|extension| extension == "html") {
            let framers = self.policy(|policy| {
                let mut origins: Vec<&str> = policy.allowed_origins.iter().map(String::as_str).collect();
                // as today's server names them: localhost first
                origins.sort_by_key(|origin| (!origin.starts_with("http://localhost:"), *origin));
                origins.join(" ")
            });
            let page = reply::text(StatusCode::OK, tokio::fs::read(file).await?);
            return Ok(reply::headers(
                page,
                &[
                    (CONTENT_TYPE, "text/html; charset=utf-8"),
                    (X_CONTENT_TYPE_OPTIONS, "nosniff"),
                    (CACHE_CONTROL, "no-store"),
                    (CONTENT_SECURITY_POLICY, &mod_csp(&framers)),
                    // its origin only, never the key in its path: a player (YouTube) refuses to play for a page that sends none
                    (REFERRER_POLICY, "strict-origin"),
                ],
            ));
        }
        let mut headers = vec![(CACHE_CONTROL, "no-store".to_owned())];
        if file.extension().is_some_and(|extension| extension == "svg") {
            headers.push((CONTENT_SECURITY_POLICY, SVG_CSP.to_owned()));
        }
        Ok(served::file(&file, headers).await?)
    }
}
