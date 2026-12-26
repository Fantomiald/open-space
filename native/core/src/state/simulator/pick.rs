//! The devices a session's simulator is picked from, and what the user's hand and keyboard say over its screen
//! (`src/state/simulator.ts`). Pure functions.

use crate::protocol::{AndroidSupport, AppKind, DeviceFamily, DevicePlatform, SimulatorApp, SimulatorDevice, SimulatorInput, SimulatorSupport};
use crate::rules::simulator::{MAX_SIMULATOR_TEXT, SIMULATOR_KEYS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phone {
    Ios,
    Android,
}

pub fn phone_of(platform: Option<&DevicePlatform>) -> Phone {
    if platform.is_some() { Phone::Android } else { Phone::Ios }
}

#[derive(Debug, PartialEq)]
pub struct DeviceGroup<'a> {
    /// none for those on
    pub version: Option<&'a str>,
    pub devices: Vec<&'a SimulatorDevice>,
}

/// The devices of a platform, or of both (none), whose name or version holds every word typed: those on first, then the
/// others by system, in the order the server lists them.
pub fn device_groups<'a>(devices: &'a [SimulatorDevice], query: &str, platform: Option<Phone>) -> Vec<DeviceGroup<'a>> {
    let query = query.to_lowercase();
    let found = devices.iter().filter(|device| {
        let said = format!("{} {}", device.name, device.version).to_lowercase();
        platform.is_none_or(|platform| phone_of(device.platform.as_ref()) == platform) && query.split_whitespace().all(|word| said.contains(word))
    });
    let (on, off): (Vec<_>, Vec<_>) = found.partition(|device| device.booted || device.session_id.is_some());
    let mut groups: Vec<DeviceGroup> = if on.is_empty() { vec![] } else { vec![DeviceGroup { version: None, devices: on }] };
    for device in off {
        let version = Some(device.version.as_str());
        match groups.iter_mut().find(|group| group.version == version) {
            Some(group) => group.devices.push(device),
            None => groups.push(DeviceGroup { version, devices: vec![device] }),
        }
    }
    groups
}

/// The device offered at once: the last one used, else the newest iPhone; never one that is another session's or was
/// turned on elsewhere, nor one its app does not run on.
pub fn proposed_device<'a>(devices: &'a [SimulatorDevice], kind: Option<&AppKind>) -> Option<&'a SimulatorDevice> {
    let needed = match kind {
        Some(AppKind::Xcode) => Some(Phone::Ios),
        Some(AppKind::Gradle) => Some(Phone::Android),
        _ => None,
    };
    let runs = |device: &&SimulatorDevice| needed.is_none_or(|needed| phone_of(device.platform.as_ref()) == needed);
    let free: Vec<_> = devices.iter().filter(runs).filter(|device| device.session_id.is_none() && !device.booted && device.broken.is_none()).collect();
    let first = |test: fn(&SimulatorDevice) -> bool| free.iter().copied().find(|device| test(device));
    first(|device| device.last).or_else(|| first(|device| device.family == DeviceFamily::Iphone)).or_else(|| free.first().copied())
}

/// What is to be installed before an app shows here.
#[derive(Debug, Clone, PartialEq)]
pub enum Lacking {
    Ios(SimulatorSupport),
    Android(AndroidSupport),
}

/// Nothing once a system the app runs on is ready; else the nearest one, Android's where Apple's cannot be.
pub fn missing_for(kind: Option<&AppKind>, ios: SimulatorSupport, android: AndroidSupport) -> Option<Lacking> {
    let (on_ios, on_android) = (kind != Some(&AppKind::Gradle), kind != Some(&AppKind::Xcode));
    if (on_ios && ios == SimulatorSupport::Ready) || (on_android && android == AndroidSupport::Ready) {
        return None;
    }
    Some(if on_ios && (!on_android || ios == SimulatorSupport::NoXcode) { Lacking::Ios(ios) } else { Lacking::Android(android) })
}

/// The kind and the name of the app the button launches.
pub fn chosen_app(app: Option<&SimulatorApp>) -> Option<(&AppKind, &str)> {
    let app = app?;
    let found = app.apps.iter().find(|each| Some(&each.id) == app.chosen.as_ref())?;
    Some((&found.kind, &found.name))
}

/// Where the pointer is on the screen as shown, held to its edges: a drag may end outside of it.
pub fn screen_fraction(size: (f64, f64), at: (f64, f64)) -> (f64, f64) {
    let within = |at: f64, side: f64| if side > 0.0 { (at / side).clamp(0.0, 1.0) } else { 0.0 };
    (within(at.0, size.0), within(at.1, size.1))
}

/// The keys held with another.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// What a key pressed over the screen sends, `key` as a browser names it. None for Shift+Tab, which leaves the screen as
/// nothing else does from the keyboard, and for Cmd+V, which comes as a paste of this computer's clipboard.
pub fn key_input(key: &str, held: Held, mac: bool) -> Option<SimulatorInput> {
    if (if mac { held.ctrl } else { held.meta }) || (held.shift && key == "Tab") {
        return None;
    }
    let mut letters = key.chars();
    let one = letters.next().filter(|_| letters.next().is_none());
    let types_sign = !mac && held.ctrl && held.alt && one.is_some_and(|sign| !sign.is_ascii_alphanumeric());
    if (held.meta || held.ctrl) && !types_sign {
        let letter = one.map(|letter| letter.to_ascii_lowercase()).filter(|letter| !held.alt && letter.is_ascii_lowercase() && *letter != 'v')?;
        return Some(SimulatorInput::Shortcut { letter: letter.into() });
    }
    if let Some(key) = SIMULATOR_KEYS.iter().find(|each| each.as_str() == key) {
        return Some(SimulatorInput::Key { key: key.clone() });
    }
    one.map(|_| SimulatorInput::Text { text: key.to_owned().into() })
}

/// Two fingers rather than one: with Option on a Mac, with Ctrl elsewhere.
pub fn pinches(held: Held, mac: bool) -> bool {
    if mac { held.alt } else { held.ctrl }
}

/// A text in pieces the server takes: it leaves out a longer one without a word.
pub fn text_pieces(text: &str) -> Vec<String> {
    let mut pieces = vec![];
    let (mut piece, mut length) = (String::new(), 0);
    for letter in text.chars() {
        // counted as the server does
        if length + letter.len_utf16() > MAX_SIMULATOR_TEXT {
            pieces.push(std::mem::take(&mut piece));
            length = 0;
        }
        length += letter.len_utf16();
        piece.push(letter);
    }
    if !piece.is_empty() {
        pieces.push(piece);
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{SimulatorKey, SimulatorOrientation};
    use crate::rules::simulator::{upright_delta, upright_point};

    fn device(name: &str) -> SimulatorDevice {
        SimulatorDevice { udid: name.into(), name: name.into(), version: "iOS 27.3".into(), family: DeviceFamily::Iphone, ..SimulatorDevice::default() }
    }

    fn names(groups: &[DeviceGroup]) -> Vec<String> {
        groups.iter().flat_map(|group| group.devices.iter().map(|device| device.name.clone())).collect()
    }

    fn offered(devices: &[SimulatorDevice], kind: Option<AppKind>) -> Option<String> {
        proposed_device(devices, kind.as_ref()).map(|device| device.name.clone())
    }

    fn some() -> [SimulatorDevice; 3] {
        [device("iPhone 18 Pro"), SimulatorDevice { booted: true, ..device("iPhone 17") }, SimulatorDevice { version: "iOS 26.5".into(), ..device("iPhone 17 Pro") }]
    }

    /// puts those on first, then the others by iOS
    #[test]
    fn puts_those_on_first_then_the_others_by_ios() {
        let devices = some();
        let groups = device_groups(&devices, "", None);
        assert_eq!(groups.iter().map(|group| group.version).collect::<Vec<_>>(), [None, Some("iOS 27.3"), Some("iOS 26.5")]);
        assert_eq!(names(&groups), ["iPhone 17", "iPhone 18 Pro", "iPhone 17 Pro"]);
    }

    /// finds by name and iOS, whatever the order of the words
    #[test]
    fn finds_by_name_and_ios() {
        assert_eq!(names(&device_groups(&some(), " 26 pro", None)), ["iPhone 17 Pro"]);
        assert!(device_groups(&some(), "pixel", None).is_empty());
    }

    /// offers the last one used, else the newest iPhone, never one already on or taken
    #[test]
    fn offers_the_last_one_used_else_the_newest_iphone() {
        let ipad = SimulatorDevice { family: DeviceFamily::Ipad, ..device("iPad mini") };
        assert_eq!(offered(&[ipad.clone(), device("iPhone Air")], None).as_deref(), Some("iPhone Air"));
        assert_eq!(offered(&[device("iPhone Air"), SimulatorDevice { last: true, ..ipad }], None).as_deref(), Some("iPad mini"));
        let taken = SimulatorDevice { last: true, session_id: Some("s2".into()), ..device("a") };
        assert_eq!(offered(&[taken, SimulatorDevice { booted: true, ..device("b") }, device("c")], None).as_deref(), Some("c"));
        assert_eq!(offered(&[], None), None);
    }

    /// gives fractions of the screen, held to its edges
    #[test]
    fn gives_fractions_of_the_screen_held_to_its_edges() {
        assert_eq!(screen_fraction((200.0, 400.0), (50.0, 200.0)), (0.25, 0.5));
        assert_eq!(screen_fraction((200.0, 400.0), (-100.0, 850.0)), (0.0, 1.0));
        assert_eq!(screen_fraction((0.0, 400.0), (0.0, 0.0)), (0.0, 0.0));
    }

    /// reads the turned screen on the upright one
    #[test]
    fn reads_the_turned_screen_on_the_upright_one() {
        let turned = SimulatorOrientation::LandscapeLeft;
        assert_eq!(upright_point(&SimulatorOrientation::Portrait, 0.2, 0.3), (0.2, 0.3));
        assert_eq!((upright_point(&turned, 0.0, 0.0), upright_point(&turned, 1.0, 0.0)), ((0.0, 1.0), (0.0, 0.0)));
        assert_eq!(upright_delta(&turned, 0.0, 0.5), (0.5, 0.0));
    }

    const NONE: Held = Held { meta: false, ctrl: false, alt: false, shift: false };
    const META: Held = Held { meta: true, ..NONE };
    const CTRL: Held = Held { ctrl: true, ..NONE };
    const ALT: Held = Held { alt: true, ..NONE };
    const ALT_GR: Held = Held { ctrl: true, alt: true, ..NONE };

    fn text(text: &str) -> Option<SimulatorInput> {
        Some(SimulatorInput::Text { text: text.to_owned().into() })
    }

    fn shortcut(letter: &str) -> Option<SimulatorInput> {
        Some(SimulatorInput::Shortcut { letter: letter.into() })
    }

    /// sends keys by name, text as it reads, and leaves ⌘V to the paste
    #[test]
    fn sends_keys_by_name_and_text_as_it_reads() {
        assert_eq!(key_input("Enter", NONE, true), Some(SimulatorInput::Key { key: SimulatorKey::Enter }));
        assert_eq!(key_input("Tab", NONE, true), Some(SimulatorInput::Key { key: SimulatorKey::Tab }));
        assert_eq!(key_input("é", NONE, true), text("é"));
        assert_eq!(key_input("a", META, true), shortcut("a"));
        for (key, held) in [("v", META), ("Shift", NONE), ("Dead", NONE), ("c", CTRL), ("Tab", Held { shift: true, ..NONE })] {
            assert_eq!(key_input(key, held, true), None, "{key}");
        }
    }

    /// takes Ctrl for its shortcuts on Windows and Linux, and leaves AltGr its signs
    #[test]
    fn takes_ctrl_for_its_shortcuts_elsewhere_and_leaves_alt_gr_its_signs() {
        assert_eq!(key_input("a", CTRL, false), shortcut("a"));
        assert_eq!(key_input("v", CTRL, false), None, "comes as a paste");
        assert_eq!(key_input("a", META, false), None);
        assert_eq!(key_input("@", ALT_GR, false), text("@"));
        assert_eq!(key_input("a", ALT_GR, false), None);
    }

    /// pinches with Option on a Mac, with Ctrl elsewhere
    #[test]
    fn pinches_with_option_on_a_mac_with_ctrl_elsewhere() {
        assert_eq!([pinches(ALT, true), pinches(CTRL, true), pinches(ALT, false), pinches(CTRL, false)], [true, false, false, true]);
    }

    fn both() -> [SimulatorDevice; 3] {
        let android = |name| SimulatorDevice { platform: Some(DevicePlatform::Android), version: "Android 16".into(), ..device(name) };
        [
            SimulatorDevice { last: true, ..device("iPhone 18") },
            SimulatorDevice { broken: Some("system-images;android-36;default;arm64-v8a".into()), ..android("Vide") },
            android("Pixel"),
        ]
    }

    /// are proposed for the app that runs on them, one that cannot start never is
    #[test]
    fn are_proposed_for_the_app_that_runs_on_them() {
        let offered_for = [None, Some(AppKind::Xcode), Some(AppKind::Gradle), Some(AppKind::Expo)].map(|kind| offered(&both(), kind).unwrap());
        assert_eq!(offered_for, ["iPhone 18", "iPhone 18", "Pixel", "iPhone 18"]);
        assert_eq!(offered(&both()[..2], Some(AppKind::Gradle)), None);
    }

    /// are asked for by what the app needs, and Android where Apple’s cannot be
    #[test]
    fn are_asked_for_by_what_the_app_needs() {
        use AndroidSupport::{NoEmulator, NoSdk, Ready as Android};
        use SimulatorSupport::{Intel, NoXcode, NotMac, Ready as Ios};
        let missing = |kind: Option<AppKind>, ios, android| missing_for(kind.as_ref(), ios, android);
        assert_eq!(missing(Some(AppKind::Gradle), Ios, NoSdk), Some(Lacking::Android(NoSdk)));
        assert_eq!(missing(Some(AppKind::Gradle), NotMac, NoEmulator), Some(Lacking::Android(NoEmulator)));
        assert_eq!(missing(Some(AppKind::Gradle), NotMac, Android), None);
        assert_eq!(missing(Some(AppKind::Xcode), NotMac, Android), Some(Lacking::Ios(NotMac)));
        assert_eq!(missing(Some(AppKind::Xcode), Ios, NoSdk), None);
        assert_eq!(missing(Some(AppKind::Expo), NotMac, NoSdk), Some(Lacking::Android(NoSdk)));
        assert_eq!(missing(Some(AppKind::Expo), NoXcode, NoSdk), Some(Lacking::Ios(NoXcode)));
        assert_eq!(missing(None, Intel, Android), None);
    }

    /// are shown together or one system at a time
    #[test]
    fn are_shown_together_or_one_system_at_a_time() {
        let shown = |platform| names(&device_groups(&both(), "", platform));
        assert_eq!(shown(None), ["iPhone 18", "Vide", "Pixel"]);
        assert_eq!((shown(Some(Phone::Ios)), shown(Some(Phone::Android))), (vec!["iPhone 18".to_owned()], vec!["Vide".to_owned(), "Pixel".to_owned()]));
    }

    #[test]
    fn a_long_paste_goes_in_pieces_the_server_takes() {
        assert!(text_pieces("").is_empty());
        assert_eq!(text_pieces("made up"), ["made up"]);
        let long = format!("{}👍b", "a".repeat(MAX_SIMULATOR_TEXT - 1));
        let pieces = text_pieces(&long);
        assert_eq!((pieces.len(), pieces.concat()), (2, long));
        assert!(pieces.iter().all(|piece| piece.encode_utf16().count() <= MAX_SIMULATOR_TEXT));
    }

    // not carried: says what a phone’s keyboard changed in its field
    // because: that field is for a phone's own keyboard, and the window runs where there is one
}
