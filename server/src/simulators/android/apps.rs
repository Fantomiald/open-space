//! The Android side of an app launched from the page (simulators::apps): its Gradle module found, built, installed and
//! opened on an emulator, its log and its errors read. What prints is read by pure functions.

use std::collections::{HashMap, HashSet};
use std::fs::{self, FileType};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use fancy_regex::Regex;
use serde_json::Value;
use shared::lists::simulator::is_bundle_id;
use shared::types::{AppConfiguration, AppLogLevel, BuildError, InstalledApp, Num};

use super::settings::shell_word;
use super::{Adb, SENT};
use crate::base::json;
use crate::simulators::Ran;
use crate::simulators::apps::build::{BuiltApp, CODE_STARTS, Said, metro_line};

const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_ERRORS: usize = 50;
const MAX_MESSAGE: usize = 2000;
const MAX_FOLDERS: usize = 60;
/// where React Native looks for its code, on the device: sent on to the port that serves it
const DEVICE_METRO: u16 = 8081;
/// Android's own apps worth opening from the page.
const SYSTEM_APPS: [(&str, &str); 4] =
    [("com.android.settings", "Settings"), ("com.android.chrome", "Chrome"), ("com.google.android.apps.photos", "Photos"), ("com.google.android.apps.maps", "Maps")];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

fn matches(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

fn cut(text: &str, at: usize) -> String {
    text.chars().take(at).collect()
}

fn last(text: &str, count: usize) -> String {
    text.chars().skip(text.chars().count().saturating_sub(count)).collect()
}

fn entries_of(folder: &Path) -> Vec<(String, FileType)> {
    let Ok(read) = fs::read_dir(folder) else { return Vec::new() };
    let mut entries: Vec<_> = read.filter_map(|entry| entry.ok()).filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.file_type().ok()?))).collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// A plain file only: a link could lead anywhere.
fn read_plain(folder: &Path, name: &str) -> String {
    let file = folder.join(name);
    let small = fs::symlink_metadata(&file).is_ok_and(|found| found.is_file() && found.len() <= MAX_FILE);
    small.then(|| fs::read(&file).ok()).flatten().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

fn script_of(folder: &Path, name: &str) -> String {
    let kts = read_plain(folder, &format!("{name}.gradle.kts"));
    if kts.is_empty() { read_plain(folder, &format!("{name}.gradle")) } else { kts }
}

/// The app modules of a Gradle project, "app" for ":app": its folders one level down, or the project itself ("").
pub fn app_modules(root: &Path) -> Vec<String> {
    static SETTINGS: LazyLock<Regex> = LazyLock::new(|| pattern(r"^settings\.gradle(?:\.kts)?$"));
    static APPLICATION: LazyLock<Regex> = LazyLock::new(|| pattern(r#"com\.android\.application["')]|libs\.plugins\.android\.?[aA]pplication"#));
    static ONLY_NAMED: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?:com\.android\.application["')]+|plugins\.android\.?[aA]pplication\))[^\n]*apply\s*\(?\s*false"#));
    static FOLDER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[\w-]+$"));
    let entries = entries_of(root);
    if !entries.iter().any(|(name, kind)| kind.is_file() && matches(&SETTINGS, name)) {
        return Vec::new();
    }
    let is_app = |folder: &Path| {
        let script = script_of(folder, "build");
        matches(&APPLICATION, &script) && !matches(&ONLY_NAMED, &script)
    };
    let modules = entries.iter().filter(|(name, kind)| kind.is_dir() && matches(&FOLDER, name) && name != "build").take(MAX_FOLDERS);
    let mut found: Vec<String> = if is_app(root) { vec![String::new()] } else { Vec::new() };
    found.extend(modules.filter(|(name, _)| is_app(&root.join(name))).map(|(name, _)| name.clone()));
    found
}

/// The command that builds an app: its project's own Gradle, which `sh` runs where the file is no program.
pub fn gradle_command(native: &Path, module: &str, configuration: &AppConfiguration, abi: Option<&str>, os: &str) -> Option<(String, Vec<String>)> {
    let windows = os == "windows";
    if !native.join(if windows { "gradlew.bat" } else { "gradlew" }).exists() {
        return None;
    }
    let task = if module.is_empty() { String::new() } else { format!(":{module}") };
    let mut args: Vec<String> = if windows { vec!["/d".into(), "/c".into(), "gradlew.bat".into()] } else { vec!["gradlew".into()] };
    args.extend([format!("{task}:assemble{}", configuration.as_str()), "--console=plain".to_owned()]);
    args.extend(abi.map(|abi| format!("-PreactNativeArchitectures={abi}")));
    Some((if windows { "cmd.exe" } else { "/bin/sh" }.to_owned(), args))
}

/// The task Gradle says it is at: "app:compileDebugKotlin".
pub fn gradle_task(line: &str) -> Option<&str> {
    line.trim().strip_prefix("> Task :").filter(|task| !task.is_empty() && !task.contains(char::is_whitespace))
}

/// The errors of Kotlin, Java, the resources and JavaScript in what Gradle printed, each once. `folders`: the session's, as
/// given and by its real path; `read` gives the text of a source that may be shown.
pub fn gradle_errors(output: &str, folders: &[PathBuf], read: impl Fn(&Path) -> Option<String>) -> Vec<BuildError> {
    static KOTLIN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^e: (file://\S+?|(?:[A-Za-z]:)?[^:]+?\.kts?):(\d+):\d+:? (.+)$"));
    static JAVA: LazyLock<Regex> = LazyLock::new(|| pattern(r"^((?:[A-Za-z]:)?[^:\s][^:]*\.java):(\d+): error: (.+)$"));
    static RESOURCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(?:ERROR: ?)?((?:[A-Za-z]:)?[^:\s][^:]*\.xml):(\d+)(?::\d+)?: (?:AAPT: )?error: (.+)$"));
    let mut errors: Vec<BuildError> = Vec::new();
    let mut seen = HashSet::new();
    for line in output.lines() {
        let Some(found) = [&*KOTLIN, &JAVA, &RESOURCE].into_iter().find_map(|regex| regex.captures(line).ok().flatten()) else { continue };
        let raw = found[1].trim();
        let file = if raw.starts_with("file:") {
            let Some(file) = url::Url::parse(raw).ok().and_then(|url| url.to_file_path().ok()) else { continue };
            file
        } else {
            PathBuf::from(raw)
        };
        let number: usize = found[2].parse().unwrap_or(0);
        let home = folders.iter().find(|folder| file.strip_prefix(folder).is_ok_and(|below| below.as_os_str() != ""));
        let code = home.filter(|_| number > 0).and_then(|_| read(&file)).and_then(|text| text.split('\n').nth(number - 1).map(|code| cut(code.trim(), 300)));
        let shown = home.and_then(|home| file.strip_prefix(home).ok()).unwrap_or(&file).to_string_lossy().into_owned();
        let message = cut(found[3].trim(), MAX_MESSAGE);
        if seen.insert((shown.clone(), number, message.clone())) && errors.len() < MAX_ERRORS {
            errors.push(BuildError { file: shown, line: Num(number as f64), message, code: code.unwrap_or_default() });
        }
    }
    errors
}

/// The processor a package is for, None when it is for all.
fn abi_of(element: &Value) -> Option<&str> {
    json::as_array(&element["filters"]).iter().find(|each| each["filterType"] == "ABI").and_then(|each| each["value"].as_str())
}

fn visit_outputs(folder: &Path, depth: usize, configuration: &str, abi: Option<&str>, found: &mut Vec<(SystemTime, BuiltApp)>) {
    let text = read_plain(folder, "output-metadata.json");
    let said = json::parse(&text).unwrap_or_default();
    let elements = json::as_array(&said["elements"]);
    let picked = elements.iter().find(|each| abi_of(each) == abi).or_else(|| elements.iter().find(|each| abi_of(each).is_none())).or_else(|| elements.first());
    let name = picked.and_then(|each| each["outputFile"].as_str()).unwrap_or_default();
    let bundle_id = json::as_string(&said["applicationId"], "");
    let variant = json::as_string(&said["variantName"], "").to_lowercase();
    if name.ends_with(".apk")
        && is_bundle_id(bundle_id)
        && variant.ends_with(&configuration.to_lowercase())
        && let Some(base) = Path::new(name).file_name()
    {
        let path = folder.join(base);
        if let Ok(made) = fs::metadata(&path).and_then(|found| found.modified()) {
            found.push((made, BuiltApp { path, bundle_id: bundle_id.to_owned(), executable: String::new() }));
        }
    }
    if depth < 3 {
        for (name, kind) in entries_of(folder) {
            if kind.is_dir() {
                visit_outputs(&folder.join(name), depth + 1, configuration, abi, found);
            }
        }
    }
}

/// The package Gradle just made, by the description it leaves beside it: the newest of the variant's, whatever its
/// flavour, and of those cut by processor the device's own (`abi`), else the one for all.
pub fn built_apk(module: &Path, configuration: &AppConfiguration, abi: Option<&str>) -> Option<BuiltApp> {
    let mut found = Vec::new();
    visit_outputs(&module.join("build/outputs/apk"), 0, configuration.as_str(), abi, &mut found);
    found.into_iter().reduce(|newest, each| if each.0 > newest.0 { each } else { newest }).map(|(_, app)| app)
}

/// What Android's own code says inside of every app: nothing the app wrote.
fn is_noise(tag: &str) -> bool {
    static NOISE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^(?:art|ashmem|chromium|cr_\w+|dalvikvm|zygote\w*|Zygote|libEGL|libGLESv\w*|EGL_emulation|HWUI|OpenGLRenderer|Choreographer|ViewRootImpl.*|InsetsController|InputMethodManager|ImeTracker|ImeFocusController|WindowOnBackDispatcher|CompatChangeReporter|ActivityThread|ResourcesManager|AssetManager2?|ApplicationLoaders|nativeloader|GraphicsEnvironment|DesktopModeFlags\w*|DesktopExperienceFlags|Gralloc\w*|BufferQueue\w*|BLASTBufferQueue|SurfaceView|Surface\w*|VRI\[.*|InteractionJankMonitor|ProfileInstaller|studio\.deploy|System|LoadedApk|FrameTracker|OnBackInvokedCallback|WM-\w+|AppCompatDelegate|ziparchive|linker|cutils-trace|DecorView|AutofillManager|Compatibility\w*|QUIC|TetheringManager|ConnectivityManager|NetworkSecurityConfig|SoLoader|ReactNative|unknown:\w+|hw-ProcessState|Process|HWComposer|PerformanceTracer|InputTransport|InputEventReceiver)$",
        )
    });
    matches(&NOISE, tag)
}

/// Whether a line of logcat says that an app's JavaScript starts: at its launch, and at each reload.
pub fn starts_code_on_android(line: &str) -> bool {
    static SCRIPT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\w/ReactNativeJS\s*: ?"));
    SCRIPT.find(line).ok().flatten().is_some_and(|found| line[found.end()..].starts_with(CODE_STARTS))
}

/// A line of `logcat -v tag` ("W/Randos( ...): text", "W/Randos: text"): the app's own, or how it fell; of a JavaScript
/// app, its console alone.
pub fn logcat_line(line: &str, script: bool) -> Option<Said> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^([VDIWEF])/(unknown:\S+?|.+?)\s*: ?(.*)$"));
    let found = LINE.captures(line.strip_suffix('\r').unwrap_or(line)).ok()??;
    let (mark, tag, words) = (&found[1], &found[2], &found[3]);
    if words.trim().is_empty() {
        return None;
    }
    let level = match mark {
        "E" | "F" => AppLogLevel::Error,
        "W" => AppLogLevel::Warn,
        _ => AppLogLevel::Info,
    };
    let text = cut(words, MAX_MESSAGE);
    let said = |level: AppLogLevel, text: String| Some(Said { level, text });
    match tag {
        "AndroidRuntime" => said(level.clone(), text).filter(|_| level == AppLogLevel::Error),
        "ReactNativeJS" => (!text.starts_with(CODE_STARTS)).then(|| Said { level: metro_line(&text).map_or(level, |(said, _)| said.level), text }),
        _ if is_noise(tag) || (script && level != AppLogLevel::Error) => None,
        _ => said(level, format!("{tag}: {text}")),
    }
}

async fn ask(adb: &Adb, args: &[&str]) -> Ran {
    adb(args.iter().map(|arg| (*arg).to_owned()).collect(), None).await
}

/// What opens an app: its first screen, as its icon would.
async fn first_screen(adb: &Adb, bundle_id: &str) -> Result<String, String> {
    static SCREEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[\w.]+/[\w.$]+$"));
    let said =
        ask(adb, &["shell", "cmd", "package", "resolve-activity", "--brief", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", bundle_id]).await.stdout;
    let screen = said.trim().lines().last().unwrap_or_default();
    if matches(&SCREEN, screen) { Ok(screen.to_owned()) } else { Err("this app has no screen to open".to_owned()) }
}

pub async fn open_android(adb: &Adb, bundle_id: &str) -> Result<(), String> {
    let screen = shell_word(&first_screen(adb, bundle_id).await?);
    let done = ask(adb, &["shell", "am", "start", "-W", "-S", "-n", &screen]).await;
    if done.code != 0 || done.stdout.lines().any(|line| line.starts_with("Error")) {
        return Err(if done.stderr.is_empty() { last(done.stdout.trim(), 500) } else { done.stderr });
    }
    Ok(())
}

pub async fn close_android(adb: &Adb, bundle_id: &str) {
    ask(adb, &["shell", "am", "force-stop", bundle_id]).await;
}

pub async fn process_of(adb: &Adb, bundle_id: &str) -> Option<String> {
    let said = ask(adb, &["shell", "pidof", "-s", bundle_id]).await.stdout;
    let pid: String = said.trim().chars().take_while(char::is_ascii_digit).collect();
    (!pid.is_empty()).then_some(pid)
}

pub async fn install_android(adb: &Adb, file: &Path) -> Result<(), String> {
    static REFUSED: LazyLock<Regex> = LazyLock::new(|| pattern(r"Failure \[.*|adb: .*"));
    let args = ["install", "-r", "-t", "-d", &file.to_string_lossy()].map(str::to_owned);
    let done = adb(args.to_vec(), Some(SENT)).await;
    let said = format!("{}{}", done.stdout, done.stderr);
    if done.code == 0 && said.lines().any(|line| line.starts_with("Success")) {
        return Ok(());
    }
    let why = REFUSED.find(&said).ok().flatten().map(|found| found.as_str().to_owned()).unwrap_or_else(|| last(said.trim(), 500));
    Err(if why.is_empty() { "adb install".to_owned() } else { why })
}

pub async fn uninstall_android(adb: &Adb, bundle_id: &str) -> Result<(), String> {
    let said = ask(adb, &["shell", "pm", "uninstall", bundle_id]).await.stdout;
    if said.lines().any(|line| line.starts_with("Success")) {
        return Ok(());
    }
    let why = last(said.trim(), 300);
    Err(if why.is_empty() { "pm uninstall".to_owned() } else { why })
}

/// The app's code, asked on the device at React Native's usual port, comes from the one that serves it here.
pub async fn reach_metro(adb: &Adb, port: u16) {
    ask(adb, &["reverse", &format!("tcp:{DEVICE_METRO}"), &format!("tcp:{port}")]).await;
}

/// An app with Expo's development client opens on a list of servers: the link that sends it to ours, by its manifest.
pub fn dev_client_link(native: &Path) -> Option<String> {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| pattern(r#"android:scheme="(exp\+[\w.-]+)""#));
    let manifest = read_plain(&native.join("app/src/main"), "AndroidManifest.xml");
    let found = SCHEME.captures(manifest.as_str()).ok()??;
    Some(format!("{}://expo-development-client/?url=http%3A%2F%2Flocalhost%3A{DEVICE_METRO}", &found[1]))
}

pub async fn open_link(adb: &Adb, url: &str) {
    ask(adb, &["shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", &shell_word(url)]).await;
}

/// The apps of `pm list packages`, the user's own first; Android gives no name there: the end of the identifier stands for
/// it.
pub fn android_apps(own: &str, all: &str, running: &str) -> Vec<InstalledApp> {
    static PACKAGE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^package:(\S+?)(?: versionCode:(\d+))?\s*$"));
    let listed = |text: &str| -> Vec<(String, String)> {
        PACKAGE
            .captures_iter(text)
            .filter_map(Result::ok)
            .map(|found| (found[1].to_owned(), found.get(2).map(|version| format!("({})", version.as_str())).unwrap_or_default()))
            .filter(|(id, _)| is_bundle_id(id))
            .collect()
    };
    let runs: HashSet<&str> = running.lines().map(str::trim).collect();
    let system: HashMap<&str, &str> = SYSTEM_APPS.into_iter().collect();
    let shown = |own: bool, (bundle_id, version): (String, String)| {
        let name = system.get(bundle_id.as_str()).map_or_else(|| bundle_id.rsplit('.').next().unwrap_or(&bundle_id).to_owned(), |name| (*name).to_owned());
        InstalledApp { running: runs.contains(bundle_id.as_str()), bundle_id, name, version, own }
    };
    let mine = listed(own).into_iter().map(|app| shown(true, app));
    let theirs = listed(all).into_iter().filter(|(id, _)| system.contains_key(id.as_str())).map(|app| shown(false, app));
    mine.chain(theirs).collect()
}

pub async fn installed_android(adb: &Adb) -> Result<Vec<InstalledApp>, String> {
    let (own, all, running) = tokio::join!(
        ask(adb, &["shell", "pm", "list", "packages", "-3", "--show-versioncode"]),
        ask(adb, &["shell", "pm", "list", "packages", "--show-versioncode"]),
        ask(adb, &["shell", "ps", "-A", "-o", "NAME"])
    );
    if all.code != 0 {
        return Err(if all.stderr.is_empty() { "adb does not answer".to_owned() } else { all.stderr });
    }
    Ok(android_apps(&own.stdout, &all.stdout, &running.stdout))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use shared::types::{AppConfiguration, AppKind, AppLogLevel};

    use super::*;
    use crate::simulators::android::testing::{device, said};
    use crate::simulators::apps::find::find_apps;
    use crate::simulators::apps::tests::folder;

    const APP: &str = "plugins { id(\"com.android.application\") version \"9.0.0\" }";

    #[test]
    fn are_its_application_modules_not_its_libraries_nor_what_the_top_only_names() {
        let root = folder(&[
            ("settings.gradle.kts", ""),
            ("build.gradle.kts", "plugins { id(\"com.android.application\") version \"9.0.0\" apply false\n alias(libs.plugins.android.application) apply false }"),
            ("app/build.gradle.kts", APP),
            ("wear/build.gradle", "apply plugin: 'com.android.application'"),
            ("kit/build.gradle.kts", "plugins { id(\"com.android.library\") }"),
            ("zoo/build.gradle.kts", "plugins { alias(libs.plugins.androidApplication) }"),
        ]);
        assert_eq!(app_modules(root.path()), ["app", "wear", "zoo"]);
        let apps: Vec<(AppKind, String, String)> = find_apps(root.path()).into_iter().map(|app| (app.found.kind, app.found.name, app.target)).collect();
        let base = root.path().file_name().unwrap().to_string_lossy().into_owned();
        let gradle = |name: &str, module: &str| (AppKind::Gradle, name.to_owned(), module.to_owned());
        assert_eq!(apps, [gradle(&base, "app"), gradle("wear", "wear"), gradle("zoo", "zoo")]);
        assert!(app_modules(folder(&[("app/build.gradle", APP)]).path()).is_empty(), "no Gradle project");
    }

    #[test]
    fn are_built_by_their_own_gradle() {
        let root = folder(&[("gradlew", ""), ("gradlew.bat", "")]);
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            gradle_command(root.path(), "app", &AppConfiguration::Debug, Some("arm64-v8a"), "linux"),
            Some(("/bin/sh".to_owned(), words(&["gradlew", ":app:assembleDebug", "--console=plain", "-PreactNativeArchitectures=arm64-v8a"])))
        );
        assert_eq!(
            gradle_command(root.path(), "", &AppConfiguration::Release, None, "windows"),
            Some(("cmd.exe".to_owned(), words(&["/d", "/c", "gradlew.bat", ":assembleRelease", "--console=plain"])))
        );
        assert_eq!(gradle_command(folder(&[("a", "")]).path(), "app", &AppConfiguration::Debug, None, "linux"), None);
    }

    #[test]
    fn are_found_where_gradle_put_them_the_newest_of_the_version_asked_for() {
        let about = |variant: &str, file: &str, id: &str| format!(r#"{{"applicationId":"{id}","variantName":"{variant}","elements":[{{"outputFile":"{file}"}}]}}"#);
        let id = "com.exemple.bal_ades";
        let free = about("freeDebug", "../../x.apk", id);
        let release = about("release", "r.apk", id);
        let root = folder(&[
            ("build/outputs/apk/free/debug/output-metadata.json", &free),
            ("build/outputs/apk/free/debug/x.apk", ""),
            ("build/outputs/apk/release/output-metadata.json", &release),
            ("build/outputs/apk/release/r.apk", ""),
        ]);
        let built = built_apk(root.path(), &AppConfiguration::Debug, None).unwrap();
        assert_eq!((built.path, built.bundle_id.as_str(), built.executable.as_str()), (root.path().join("build/outputs/apk/free/debug/x.apk"), id, ""));
        let cut = |abi: &str| format!(r#"{{"outputFile":"{abi}.apk","filters":[{{"filterType":"ABI","value":"{abi}"}}]}}"#);
        let split =
            format!(r#"{{"applicationId":"com.exemple","variantName":"debug","elements":[{},{},{{"outputFile":"all.apk","filters":[]}}]}}"#, cut("armeabi-v7a"), cut("arm64-v8a"));
        let root = folder(&[
            ("build/outputs/apk/debug/output-metadata.json", &split),
            ("build/outputs/apk/debug/armeabi-v7a.apk", ""),
            ("build/outputs/apk/debug/arm64-v8a.apk", ""),
            ("build/outputs/apk/debug/all.apk", ""),
        ]);
        let picked = |abi| built_apk(root.path(), &AppConfiguration::Debug, Some(abi)).unwrap().path.file_name().unwrap().to_owned();
        assert_eq!([picked("arm64-v8a"), picked("x86_64")], ["arm64-v8a.apk", "all.apk"]);
        let option = about("debug", "a.apk", "-x; rm");
        let root = folder(&[("build/outputs/apk/debug/output-metadata.json", &option), ("build/outputs/apk/debug/a.apk", "")]);
        assert!(built_apk(root.path(), &AppConfiguration::Debug, None).is_none());
    }

    #[test]
    fn say_where_a_build_is_and_its_errors_at_their_place_in_the_folder() {
        assert_eq!(gradle_task("> Task :app:compileDebugKotlin"), Some("app:compileDebugKotlin"));
        assert_eq!(gradle_task("> Task :app:x UP-TO-DATE"), None);
        let root = std::env::temp_dir().join("projet");
        let at = |name: &str| root.join(name).display().to_string();
        let file = url::Url::from_file_path(root.join("Main.kt")).unwrap();
        let output = [
            format!("e: {file}:2:5 Unresolved reference 'ajouter'."),
            format!("{}:1: error: cannot find symbol", at("Main.java")),
            format!("{}:1: error: cannot find symbol", at("Main.java")),
            format!("ERROR: {}:4: AAPT: error: attribute x not found.", root.join("res").join("a.xml").display()),
            "w: file:///x.kt:1:1 unused".to_owned(),
            "/ailleurs/B.java:9: error: no".to_owned(),
        ]
        .join("\n");
        let read = |file: &Path| Some(if file.extension().is_some_and(|kind| kind == "kt") { "un\n  ajouter()\n" } else { "code" }.to_owned());
        let errors = gradle_errors(&output, std::slice::from_ref(&root), read);
        let told: Vec<(&str, f64, &str)> = errors.iter().map(|error| (error.file.as_str(), error.line.0, error.code.as_str())).collect();
        let resource = PathBuf::from("res").join("a.xml").display().to_string();
        assert_eq!(told, [("Main.kt", 2.0, "ajouter()"), ("Main.java", 1.0, "code"), (resource.as_str(), 4.0, ""), ("/ailleurs/B.java", 9.0, "")]);
    }

    #[test]
    fn say_when_an_apps_javascript_starts() {
        assert!(starts_code_on_android("I/ReactNativeJS: Running \"Nue\" with {}"));
        for line in ["I/ReactNativeJS: prêt", "I/Balades: Running \"Nue\" with {}", ""] {
            assert!(!starts_code_on_android(line), "{line}");
        }
    }

    #[test]
    fn tell_the_apps_own_lines_from_those_of_android() {
        let told = |line, script| logcat_line(line, script).map(|said| (said.level, said.text));
        assert_eq!(told("W/Balades : sentier fermé", false), Some((AppLogLevel::Warn, "Balades: sentier fermé".to_owned())));
        assert_eq!(told("I/Choreographer: Skipped 30 frames!", false), None);
        assert_eq!(told("E/AndroidRuntime: java.lang.IllegalStateException: carte", true), Some((AppLogLevel::Error, "java.lang.IllegalStateException: carte".to_owned())));
        assert_eq!(told("I/ReactNativeJS: prêt", true), Some((AppLogLevel::Info, "prêt".to_owned())));
        assert_eq!(told("E/unknown:ReactHost: \tat com.facebook.react.X", true), None, "React Native's own, whose tag holds a colon");
        assert_eq!(told("I/ReactNativeJS: Running \"Nue\" with {}", true), None);
        assert_eq!(told("D/Balades: bas", true), None, "a JavaScript app speaks by its console");
        assert_eq!(told("--------- beginning of main", false), None);
    }

    #[tokio::test]
    async fn refuse_an_install_and_a_screen_that_android_refused_though_adb_says_all_is_well() {
        let (old, _) = device(|_| said("Performing Streamed Install\nFailure [INSTALL_FAILED_OLDER_SDK]"));
        assert!(install_android(&old, Path::new("/a.apk")).await.unwrap_err().contains("INSTALL_FAILED_OLDER_SDK"));
        let (none, _) = device(|_| said("No activity found"));
        assert!(open_android(&none, "com.exemple").await.unwrap_err().contains("no screen"));
        let (adb, asked) = device(|_| said("com.exemple/.Main$Alias"));
        open_android(&adb, "com.exemple").await.unwrap();
        assert!(asked.borrow()[1].ends_with("-n 'com.exemple/.Main$Alias'"), "whole for the device's shell");
    }

    #[test]
    fn list_the_users_apps_then_the_few_of_android_worth_opening() {
        let all = "package:com.exemple.bal_ades versionCode:3\npackage:com.android.settings versionCode:36\npackage:com.android.shell versionCode:36\n";
        let found: Vec<(String, String, String, bool, bool)> = android_apps("package:com.exemple.bal_ades versionCode:3\n", all, "NAME\ncom.android.settings\n")
            .into_iter()
            .map(|app| (app.bundle_id, app.name, app.version, app.own, app.running))
            .collect();
        let row = |id: &str, name: &str, version: &str, own, running| (id.to_owned(), name.to_owned(), version.to_owned(), own, running);
        assert_eq!(found, [row("com.exemple.bal_ades", "bal_ades", "(3)", true, false), row("com.android.settings", "Settings", "(36)", false, true)]);
    }

    #[test]
    fn send_expos_development_client_to_the_server_of_the_code() {
        let manifest = folder(&[("app/src/main/AndroidManifest.xml", "<data android:scheme=\"exp+carnet\"/>")]);
        assert_eq!(dev_client_link(manifest.path()).unwrap(), "exp+carnet://expo-development-client/?url=http%3A%2F%2Flocalhost%3A8081");
        assert_eq!(dev_client_link(folder(&[("a", "")]).path()), None);
    }
}
