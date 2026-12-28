//! The settings of an Android emulator, to test an app: the same ones as a simulator's (simulators::settings), read from
//! the device and set through `adb`. What goes to the device's own shell is a word of ours, or whole in single quotes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::lists::simulator::{is_route, openable_url, place_of};
use shared::types::{Appearance, PermissionAnswer, Record, SimulatorSettings, SimulatorSettingsAction, TextSize};

use super::{Adb, SENT};
use crate::simulators::Ran;

/// Android's text sizes, by the names of iOS's: a scale of the usual size.
const SCALES: [(TextSize, f64); 7] = [
    (TextSize::Small, 0.85),
    (TextSize::Large, 1.0),
    (TextSize::ExtraLarge, 1.15),
    (TextSize::ExtraExtraLarge, 1.3),
    (TextSize::ExtraExtraExtraLarge, 1.5),
    (TextSize::AccessibilityMedium, 1.8),
    (TextSize::AccessibilityLarge, 2.0),
];

const NAMES: [(&str, &[&str]); 8] = [
    ("camera", &["CAMERA"]),
    ("microphone", &["RECORD_AUDIO"]),
    ("photos", &["READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO", "READ_MEDIA_VISUAL_USER_SELECTED", "READ_EXTERNAL_STORAGE"]),
    ("notifications", &["POST_NOTIFICATIONS"]),
    ("location", &["ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION"]),
    ("contacts", &["READ_CONTACTS", "WRITE_CONTACTS"]),
    ("calendar", &["READ_CALENDAR", "WRITE_CALENDAR"]),
    ("motion", &["ACTIVITY_RECOGNITION"]),
];

fn names_of(permission: &str) -> Option<&'static [&'static str]> {
    NAMES.iter().find(|(name, _)| *name == permission).map(|(_, names)| *names)
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

fn matches(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// For the device's shell, which reads the words of `adb shell` again.
pub fn shell_word(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// What the user answered to an app, by `dumpsys package`: only the permissions it asks for.
pub fn android_answers(dump: &str) -> Record<PermissionAnswer> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"android\.permission\.(\w+): granted=(true|false)(?:, flags=\[([^\]]*)\])?"));
    static SET: LazyLock<Regex> = LazyLock::new(|| pattern("USER_SET|USER_FIXED"));
    let said: HashMap<String, PermissionAnswer> = LINE
        .captures_iter(dump)
        .filter_map(Result::ok)
        .map(|found| {
            let denied = matches(&SET, found.get(3).map_or("", |flags| flags.as_str()));
            let answer = match &found[2] {
                "true" => PermissionAnswer::Granted,
                _ if denied => PermissionAnswer::Denied,
                _ => PermissionAnswer::Ask,
            };
            (found[1].to_owned(), answer)
        })
        .collect();
    NAMES
        .iter()
        .filter_map(|(permission, names)| {
            let answers: Vec<&PermissionAnswer> = names.iter().filter_map(|name| said.get(*name)).collect();
            let first = [PermissionAnswer::Granted, PermissionAnswer::Denied, PermissionAnswer::Ask].into_iter().find(|each| answers.contains(&each))?;
            Some(((*permission).to_owned(), first))
        })
        .collect()
}

pub async fn read_android(adb: &Adb, bundle_id: Option<&str>, place: Option<String>) -> SimulatorSettings {
    let said = async |args: &[&str]| adb(std::iter::once("shell").chain(args.iter().copied()).map(str::to_owned).collect(), None).await.stdout.trim().to_owned();
    let permissions = async {
        match bundle_id {
            Some(bundle_id) => Some(said(&["dumpsys", "package", bundle_id]).await),
            None => None,
        }
    };
    let (night, contrast, scale, permissions) = tokio::join!(
        said(&["cmd", "uimode", "night"]),
        said(&["settings", "get", "secure", "high_text_contrast_enabled"]),
        said(&["settings", "get", "system", "font_scale"]),
        permissions
    );
    let size = scale.parse::<f64>().ok().filter(|size| *size > 0.0).unwrap_or(1.0);
    let closest = SCALES.iter().min_by(|a, b| (a.1 - size).abs().total_cmp(&(b.1 - size).abs())).map(|(name, _)| name.clone());
    SimulatorSettings {
        appearance: if night.contains("yes") { Some(Appearance::Dark) } else { night.contains("no").then_some(Appearance::Light) },
        contrast: Some(contrast == "1"),
        text_size: closest,
        sizes: Some(SCALES.iter().map(|(name, _)| name.clone()).collect()),
        place,
        bundle_id: bundle_id.map(str::to_owned),
        permissions: permissions.map(|dump| android_answers(&dump)),
    }
}

/// One `adb` command, refused when it says so in words though it ends well.
async fn must(adb: &Adb, args: &[&str]) -> Result<(), String> {
    static REFUSED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^Error\b|^Exception\b"));
    let limit = (args.first() == Some(&"push")).then_some(SENT);
    let done = adb(args.iter().map(|arg| (*arg).to_owned()).collect(), limit).await;
    let said = done.stdout.trim();
    if done.code == 0 && !matches(&REFUSED, &done.stdout) {
        return Ok(());
    }
    Err(Some(done.stderr.clone())
        .filter(|why| !why.is_empty())
        .or_else(|| Some(said.chars().take(500).collect()).filter(|why: &String| !why.is_empty()))
        .unwrap_or_else(|| format!("adb {}", args.get(1).unwrap_or(&""))))
}

async fn shell(adb: &Adb, args: &[&str]) -> Result<(), String> {
    let all: Vec<&str> = std::iter::once("shell").chain(args.iter().copied()).collect();
    must(adb, &all).await
}

async fn asked(adb: &Adb, args: &[&str]) -> Ran {
    adb(args.iter().map(|arg| (*arg).to_owned()).collect(), None).await
}

async fn answer(adb: &Adb, bundle_id: &str, permission: &str, given: &PermissionAnswer) -> Result<(), String> {
    let names = names_of(permission).ok_or("Android has no such permission")?;
    // an app asks for some of them only: refused for the others, one is enough
    let done = futures_util::future::join_all(names.iter().map(async |name| {
        let full = format!("android.permission.{name}");
        if *given == PermissionAnswer::Ask {
            asked(adb, &["shell", "pm", "clear-permission-flags", bundle_id, &full, "user-set", "user-fixed"]).await;
        }
        let verb = if *given == PermissionAnswer::Granted { "grant" } else { "revoke" };
        let done = asked(adb, &["shell", "pm", verb, bundle_id, &full]).await;
        if *given == PermissionAnswer::Denied && done.code == 0 {
            asked(adb, &["shell", "pm", "set-permission-flags", bundle_id, &full, "user-set", "user-fixed"]).await;
        }
        let refused = done.code != 0 || format!("{}{}", done.stdout, done.stderr).contains("Exception");
        if !refused {
            return None;
        }
        Some(if done.stderr.is_empty() { done.stdout } else { done.stderr })
    }))
    .await;
    if done.iter().any(Option::is_none) {
        return Ok(());
    }
    let why: String = done.into_iter().flatten().next().unwrap_or_default().trim().lines().next().unwrap_or_default().chars().take(300).collect();
    Err(if why.is_empty() { "this app does not ask for it".to_owned() } else { why })
}

/// Sets what the action says; reading and erasing are not done here. `media`: the file of an upload, when it is a picture,
/// a video or a contact.
pub async fn set_android(adb: &Adb, action: &SimulatorSettingsAction, media: &dyn Fn(&str) -> Option<PathBuf>) -> Result<(), String> {
    use SimulatorSettingsAction as A;
    match action {
        A::Read { .. } | A::Erase => Ok(()),
        A::Appearance { value } => shell(adb, &["cmd", "uimode", "night", if *value == Appearance::Dark { "yes" } else { "no" }]).await,
        A::Contrast { on } => shell(adb, &["settings", "put", "secure", "high_text_contrast_enabled", if *on { "1" } else { "0" }]).await,
        A::TextSize { value } => {
            let (_, scale) = SCALES.iter().find(|(name, _)| name == value).ok_or("Android has no such text size")?;
            shell(adb, &["settings", "put", "system", "font_scale", &crate::base::text::number(*scale)]).await
        }
        A::Place { place } => {
            let point = place.as_deref().filter(|place| !is_route(place)).and_then(place_of).ok_or("unknown place")?;
            let (latitude, longitude) = point.split_once(',').ok_or("unknown place")?;
            must(adb, &["emu", "geo", "fix", longitude, latitude]).await
        }
        A::Permission { bundle_id, permission, answer: given } => answer(adb, bundle_id, permission.as_str(), given).await,
        A::AskAgain { bundle_id } => {
            let dump = asked(adb, &["shell", "dumpsys", "package", bundle_id]).await.stdout;
            for (permission, _) in android_answers(&dump).iter() {
                answer(adb, bundle_id, permission, &PermissionAnswer::Ask).await?;
            }
            Ok(())
        }
        A::Notify { .. } => Err("Android takes no notification from outside of the app".to_owned()),
        A::Open { url } => {
            let url = openable_url(url).ok_or("this link cannot be opened")?;
            shell(adb, &["am", "start", "-W", "-a", "android.intent.action.VIEW", "-d", &shell_word(&url)]).await
        }
        A::Media { uploads } => {
            let files: Vec<PathBuf> =
                uploads.iter().filter_map(|upload| media(upload)).filter(|file| file.extension().is_none_or(|kind| !kind.eq_ignore_ascii_case("vcf"))).collect();
            if files.is_empty() || files.len() != uploads.len() {
                return Err("no picture nor video".to_owned());
            }
            for file in files {
                let name: String =
                    file.file_name().unwrap_or_default().to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect();
                let there = format!("/sdcard/Pictures/{name}");
                must(adb, &["push", &file.to_string_lossy(), &there]).await?;
                shell(adb, &["content", "call", "--uri", "content://media", "--method", "scan_file", "--arg", &there]).await?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use shared::types::{Appearance, PermissionAnswer, SimulatorPermission, SimulatorSettingsAction as A, TextSize};

    use super::*;
    use crate::simulators::android::testing::{device, said};

    const DUMP: &str = "android.permission.CAMERA: granted=false, flags=[ USER_SET|USER_SENSITIVE_WHEN_DENIED]
 android.permission.ACCESS_FINE_LOCATION: granted=true, flags=[ X]
 android.permission.POST_NOTIFICATIONS: granted=false, flags=[ X]
 android.permission.INTERNET: granted=true";

    #[tokio::test]
    async fn are_read_from_the_device_with_only_the_permissions_the_app_asks_for() {
        let answers = android_answers(DUMP);
        let told: Vec<(&str, &str)> = answers.iter().map(|(name, answer)| (name, answer.as_str())).collect();
        assert_eq!(told, [("camera", "denied"), ("notifications", "ask"), ("location", "granted")]);
        let (adb, _) = device(|line| {
            said(if line.contains("uimode") {
                "Night mode: yes"
            } else if line.contains("font_scale") {
                "1.3"
            } else if line.contains("contrast") {
                "null"
            } else {
                DUMP
            })
        });
        let read = read_android(&adb, Some("com.exemple"), Some("1,2".to_owned())).await;
        assert_eq!((read.appearance, read.contrast, read.text_size, read.place.as_deref()), (Some(Appearance::Dark), Some(false), Some(TextSize::ExtraExtraLarge), Some("1,2")));
        assert_eq!(read.permissions.unwrap().get("location"), Some(&PermissionAnswer::Granted));
        assert!(read_android(&adb, None, None).await.permissions.is_none());
    }

    async fn set(adb: &Adb, action: A) -> Result<(), String> {
        set_android(adb, &action, &|_| None).await
    }

    #[tokio::test]
    async fn keep_what_the_user_or_the_app_wrote_in_one_word_for_the_devices_shell() {
        let (adb, asked) = device(|_| said(""));
        set(&adb, A::Open { url: "app://x';reboot;'".to_owned() }).await.unwrap();
        assert_eq!(asked.borrow()[0], "shell am start -W -a android.intent.action.VIEW -d 'app://x'\\'';reboot;'\\'''");
        assert_eq!(shell_word("$(id)"), "'$(id)'");
        assert!(set(&adb, A::Open { url: "file:///data/x".to_owned() }).await.unwrap_err().contains("cannot be opened"));
        set(&adb, A::Place { place: Some("48.8,2.3".to_owned()) }).await.unwrap();
        assert_eq!(asked.borrow().last().unwrap(), "emu geo fix 2.3 48.8", "the longitude first");
    }

    #[tokio::test]
    async fn say_what_android_refused_though_adb_says_all_is_well() {
        let (refusing, _) = device(|_| said("Error: Activity not started, unable to resolve Intent"));
        assert!(set(&refusing, A::Open { url: "rien://x".to_owned() }).await.unwrap_err().contains("unable to resolve"));
        let (denying, _) = device(|_| said("java.lang.SecurityException: not requested"));
        let grant = |permission| A::Permission { bundle_id: "com.exemple".to_owned(), permission, answer: PermissionAnswer::Granted };
        assert!(set(&denying, grant(SimulatorPermission::Camera)).await.unwrap_err().contains("SecurityException"));
        let (quiet, _) = device(|_| said(""));
        assert!(set(&quiet, grant(SimulatorPermission::Reminders)).await.unwrap_err().contains("no such permission"));
        assert!(set(&quiet, A::Notify { bundle_id: "com.exemple".to_owned(), payload: "{}".to_owned() }).await.unwrap_err().contains("no notification"));
    }

    #[tokio::test]
    async fn puts_a_picture_in_the_devices_library_and_no_contact() {
        let (adb, asked) = device(|_| said(""));
        set_android(&adb, &A::Media { uploads: vec!["a".to_owned()] }, &|_| Some("/up/my photo.png".into())).await.unwrap();
        assert_eq!(asked.borrow()[0], "push /up/my photo.png /sdcard/Pictures/my_photo.png");
        assert!(asked.borrow()[1].ends_with("--arg /sdcard/Pictures/my_photo.png"));
        for refused in [None, Some("/up/friends.VCF".into())] {
            let refused: Option<std::path::PathBuf> = refused;
            assert!(set_android(&adb, &A::Media { uploads: vec!["a".to_owned()] }, &move |_| refused.clone()).await.unwrap_err().contains("no picture"));
        }
    }
}
