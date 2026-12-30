//! What `snowkite-server machine` says, in the two languages Snowkite speaks.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use shared::types::{AccessWait, Language};

pub(super) struct Words {
    pub usage: &'static str,
    pub not_running: fn(u32, &str) -> String,
    pub refused: fn(u32) -> String,
    pub stranger: fn(u32) -> String,
    pub in_the_app: &'static str,
    pub lost: &'static str,
    pub no_answer: &'static str,
    pub off: &'static str,
    pub ready: fn(&str) -> String,
    pub waiting: fn(&AccessWait) -> &'static str,
    pub detail: fn(&str) -> String,
    pub full: fn(u64) -> String,
    pub paste: &'static str,
    pub asking: &'static str,
    pub request: fn(&str) -> String,
    pub compare: fn(&str) -> String,
    pub confirm: &'static str,
    pub linked: fn(&str) -> String,
    pub linked_elsewhere: fn(&str) -> String,
    pub not_linked: &'static str,
    pub cancelled: &'static str,
    pub none: &'static str,
    /// the name, and when it was last seen (ms since 1970) as the language writes a date
    pub computer: fn(&str, i64, &TimeZone) -> String,
    pub unknown: fn(&str) -> String,
    pub revoked: fn(&str) -> String,
}

pub(super) fn words(language: &Language) -> &'static Words {
    if *language == Language::Fr { &FR } else { &EN }
}

fn at(millis: i64, zone: &TimeZone) -> jiff::ZonedDateTime {
    // a date out of range is one no server writes
    Timestamp::from_millisecond(millis).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned_datetime(zone.clone())
}

/// `new Date(millis).toLocaleString('en-US')`
pub(super) fn en_date(millis: i64, zone: &TimeZone) -> String {
    let at = at(millis, zone);
    let (hour, half) = ((at.hour() + 11) % 12 + 1, if at.hour() < 12 { "AM" } else { "PM" });
    format!("{}/{}/{}, {hour}:{:02}:{:02} {half}", at.month(), at.day(), at.year(), at.minute(), at.second())
}

/// `new Date(millis).toLocaleString('fr-FR')`
pub(super) fn fr_date(millis: i64, zone: &TimeZone) -> String {
    let at = at(millis, zone);
    format!("{:02}/{:02}/{} {:02}:{:02}:{:02}", at.day(), at.month(), at.year(), at.hour(), at.minute(), at.second())
}

const EN: Words = Words {
    usage: "Usage: snowkite-server machine on|off|link|list|revoke <name>|status",
    not_running: |port, dir| format!("Snowkite is not running on port {port} (data folder: {dir}). Start it with: snowkite-server"),
    refused: |port| format!("Snowkite on port {port} refused this command: run it with the same OFFICE_DIR as the server."),
    stranger: |port| {
        format!(
            "The program on port {port} did not prove it is your Snowkite, so nothing secret was sent to it. Update and restart Snowkite, and use the same OFFICE_DIR as the server."
        )
    },
    in_the_app: "The Snowkite app keeps its secret in the system’s keychain: do this in the app, in Settings > Devices.",
    lost: "Snowkite stopped answering.",
    no_answer: "Snowkite did not answer in time.",
    off: "Remote access is off. Turn it on with: snowkite-server machine on",
    ready: |address| format!("Remote access is ready: {address}"),
    waiting: |reason| match reason {
        AccessWait::Starting => "Tailscale is still starting. Look again in a moment with: snowkite-server machine status",
        AccessWait::NoTailscale => "Tailscale is not installed: get it from tailscale.com/download, sign in, then run this again.",
        AccessWait::SignedOut => "Tailscale is stopped or signed out: run \"tailscale up\" (with sudo on Linux), then run this again.",
        AccessWait::HttpsOff => {
            "Tailscale refuses the https address: turn on \"HTTPS Certificates\" at login.tailscale.com/admin/dns, then run this again. On Linux your user may also need: sudo tailscale set --operator=$USER"
        }
        AccessWait::Taken => "Another program uses port 443 of this computer’s Tailscale address (tailscale serve): stop it, then run this again.",
        AccessWait::Failed | AccessWait::Other(_) => "Tailscale could not serve the address. On Linux your user may need: sudo tailscale set --operator=$USER",
    },
    detail: |detail| format!("Tailscale said: {detail}"),
    full: |max| format!("{max} devices are linked already, the most there can be: unlink one first."),
    paste: "On the other computer, open Settings > Devices > Link a device > “Drive another computer” and paste this address (good for 2 minutes):",
    asking: "Waiting for it…",
    request: |name| format!("“{name}” asks to be linked. It will get a terminal and the files of this computer, as much as an SSH session."),
    compare: |digits| format!("Check that it shows the same code: {digits}"),
    confirm: "Link it? y/N ",
    linked: |name| format!("Linked: {name}"),
    linked_elsewhere: |name| format!("Linked: {name}. It was accepted in Snowkite, in Settings > Devices. To unlink it: snowkite-server machine revoke <name>"),
    not_linked: "Not linked.",
    cancelled: "Not linked: the request was refused, cancelled or timed out. Start again with: snowkite-server machine link",
    none: "No computer is linked.",
    computer: |name, seen, zone| format!("{name} (last seen {})", en_date(seen, zone)),
    unknown: |name| format!("No linked computer is named “{name}”."),
    revoked: |name| format!("Unlinked: {name}"),
};

const FR: Words = Words {
    usage: "Usage : snowkite-server machine on|off|link|list|revoke <nom>|status",
    not_running: |port, dir| format!("Snowkite ne tourne pas sur le port {port} (dossier de données : {dir}). Lance-le avec : snowkite-server"),
    refused: |port| format!("Snowkite sur le port {port} a refusé la commande : lance-la avec le même OFFICE_DIR que le serveur."),
    stranger: |port| {
        format!(
            "Le programme du port {port} n’a pas prouvé qu’il est ton Snowkite : rien de secret ne lui a été envoyé. Mets Snowkite à jour et relance-le, avec le même OFFICE_DIR que le serveur."
        )
    },
    in_the_app: "L’app Snowkite garde son secret dans le trousseau du système : fais-le dans l’app, dans Réglages > Appareils.",
    lost: "Snowkite ne répond plus.",
    no_answer: "Snowkite n’a pas répondu à temps.",
    off: "L’accès à distance est éteint. Allume-le avec : snowkite-server machine on",
    ready: |address| format!("Accès à distance prêt : {address}"),
    waiting: |reason| match reason {
        AccessWait::Starting => "Tailscale démarre encore. Regarde à nouveau dans un instant avec : snowkite-server machine status",
        AccessWait::NoTailscale => "Tailscale n’est pas installé : prends-le sur tailscale.com/download, connecte-toi, puis relance cette commande.",
        AccessWait::SignedOut => "Tailscale est arrêté ou déconnecté : lance « tailscale up » (avec sudo sous Linux), puis relance cette commande.",
        AccessWait::HttpsOff => {
            "Tailscale refuse l’adresse https : active « HTTPS Certificates » sur login.tailscale.com/admin/dns, puis relance cette commande. Sous Linux, ton utilisateur peut aussi avoir besoin de : sudo tailscale set --operator=$USER"
        }
        AccessWait::Taken => "Un autre programme occupe le port 443 de l’adresse Tailscale de cet ordinateur (tailscale serve) : arrête-le, puis relance cette commande.",
        AccessWait::Failed | AccessWait::Other(_) => {
            "Tailscale n’a pas pu servir l’adresse. Sous Linux, ton utilisateur peut avoir besoin de : sudo tailscale set --operator=$USER"
        }
    },
    detail: |detail| format!("Tailscale a répondu : {detail}"),
    full: |max| format!("{max} appareils sont déjà liés, le maximum : délie-en un d’abord."),
    paste: "Sur l’autre ordinateur, ouvre Réglages > Appareils > Lier un appareil > « Piloter un autre ordinateur » et colle cette adresse (valable 2 minutes) :",
    asking: "En attente…",
    request: |name| format!("« {name} » demande à être lié. Il aura un terminal et les fichiers de cet ordinateur, autant qu’une session SSH."),
    compare: |digits| format!("Vérifie qu’il affiche le même code : {digits}"),
    confirm: "Le lier ? o/N ",
    linked: |name| format!("Lié : {name}"),
    linked_elsewhere: |name| format!("Lié : {name}. Il a été accepté dans Snowkite, dans Réglages > Appareils. Pour le délier : snowkite-server machine revoke <nom>"),
    not_linked: "Pas lié.",
    cancelled: "Pas lié : la demande a été refusée, annulée ou a expiré. Recommence avec : snowkite-server machine link",
    none: "Aucun ordinateur n’est lié.",
    computer: |name, seen, zone| format!("{name} (vu le {})", fr_date(seen, zone)),
    unknown: |name| format!("Aucun ordinateur lié ne s’appelle « {name} »."),
    revoked: |name| format!("Délié : {name}"),
};
