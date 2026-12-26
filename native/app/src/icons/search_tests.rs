use super::super::tools;
use super::*;

const LANGUAGES: [&str; 2] = ["fr", "en"];

fn finds(asked: &str, icon: &str) {
    assert!(icons_named(asked).contains(&icon), "{asked} does not find {icon}");
}

/// The words, the labels and the order are those of the page.
#[test]
fn every_word_is_the_one_of_the_page() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/lib/mod-icon-search.ts"));
    for (name, fr, en) in WORDS {
        assert!(source.contains(&format!("{name}: {{ fr: '{fr}', en: '{en}' }}")) || source.contains(&format!("'{name}': {{ fr: '{fr}', en: '{en}' }}")), "{name}");
    }
    let mods = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/mods.ts"));
    let names = mods.split_once("MOD_ICONS = [").and_then(|(_, rest)| rest.split_once("] as const")).expect("the names").0;
    let names: Vec<&str> = names.split('\'').skip(1).step_by(2).collect();
    assert_eq!(mod_icons().collect::<Vec<_>>(), names);
    let labels = source.split_once("LOGO_LABELS").and_then(|(_, rest)| rest.split_once("\n};")).expect("the labels").0;
    assert_eq!(labels.matches(": '").count(), tools::names().filter_map(written).count());
    for (name, label) in tools::names().filter_map(|name| Some((name, written(name)?))) {
        assert!(labels.contains(&format!(" {name}: '{label}'")) || labels.contains(&format!("'{name}': '{label}'")), "{name}");
    }
}

/// gives each icon a label of its own in each language
#[test]
fn each_icon_has_a_label_of_its_own_in_each_language() {
    for language in LANGUAGES {
        let mut labels: Vec<&str> = mod_icons().map(|name| icon_label(name, language)).collect();
        assert!(labels.iter().all(|label| !label.is_empty()), "{language}");
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), WORDS.len(), "labels given twice in {language}");
    }
    assert_eq!((icon_label("pull-request", "fr"), icon_label("coins", "fr"), icon_label("coins", "en")), ("Pull request", "Pièces", "Coins"));
}

/// finds an icon by what people call it, in French or in English
#[test]
fn an_icon_is_found_by_what_people_call_it() {
    let french = [("facture", "receipt"), ("branche", "branch"), ("argent", "coins"), ("maison", "home"), ("calendrier", "calendar")];
    let english = [("invoice", "receipt"), ("money", "coins"), ("email", "mail"), ("settings", "wrench"), ("pull request", "pull-request")];
    for (asked, icon) in french.into_iter().chain(english) {
        finds(asked, icon);
    }
    for icon in ["branch", "merge", "commit", "pull-request"] {
        finds("git", icon);
    }
}

/// ignores case, accents, hyphens, spaces and a plural
#[test]
fn case_accents_hyphens_spaces_and_a_plural_do_not_count() {
    for asked in ["pull request", "Pull-Request", "PULLREQUEST", " pull  requests "] {
        finds(asked, "pull-request");
    }
    for asked in ["écran", "ecran", "ÉCRANS"] {
        finds(asked, "monitor");
    }
}

/// still finds each icon by the name an agent writes
#[test]
fn each_icon_is_found_by_its_name() {
    for name in mod_icons() {
        finds(name, name);
    }
}

/// gives everything for an empty search and nothing for an unknown word
#[test]
fn an_empty_search_gives_all_and_an_unknown_word_nothing() {
    assert_eq!(icons_named(" "), mod_icons().collect::<Vec<_>>());
    assert_eq!(logos_named(" ").len(), tools::names().count());
    for asked in ["zzzz", "???"] {
        assert!(icons_named(asked).is_empty() && logos_named(asked).is_empty(), "{asked}");
    }
}

/// names the logos as their makers write them, and finds them that way
#[test]
fn a_logo_is_named_and_found_as_its_maker_writes_it() {
    assert_eq!((logo_label("googleanalytics"), logo_label("slack")), ("Google Analytics".into(), "Slack".into()));
    for asked in ["Google Analytics", "google-analytics", "analytics"] {
        assert!(logos_named(asked).contains(&"googleanalytics"), "{asked}");
    }
    assert_eq!(logos_named("jira"), ["atlassian"]);
}

/// The page's own search and this one, asked the same words: every start of every term, and every logo.
#[test]
fn the_page_finds_the_same_for_the_same_words() {
    let mut asked: Vec<String> = WORDS.iter().flat_map(|(name, fr, en)| [*name].into_iter().chain(terms(fr)).chain(terms(en))).map(str::to_owned).collect();
    asked.extend(tools::names().map(logo_label));
    asked.extend(
        [
            "",
            " ",
            "s",
            "as",
            "bus",
            "ss",
            "œ",
            "É",
            "l’",
            "sonarcloud",
            "gtm",
            "my-growthbook-mcp",
            "mcp-server-git",
            "video-render",
            "my chrome devtools",
            "work-google-drive",
            "GSC",
            "twitter",
            "日本",
            "a b",
        ]
        .map(str::to_owned),
    );
    let cut: Vec<String> = asked.iter().map(|term| term.chars().take(4).collect()).collect();
    asked.extend(cut);
    let script = "const { iconsNamed, logosNamed } = await import(process.argv[1]);
        const asked = JSON.parse(process.argv[2]);
        console.log(JSON.stringify(asked.map((each) => [iconsNamed(each), logosNamed(each)])));";
    let module = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("src/lib/mod-icon-search.ts");
    let module = format!("file://{}", module.display());
    let done = std::process::Command::new("node").args(["--input-type=module", "-e", script, &module, &serde_json::to_string(&asked).unwrap()]).output().expect("node");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    let page: Vec<(Vec<String>, Vec<String>)> = serde_json::from_slice(&done.stdout).unwrap();
    for (asked, (icons, logos)) in asked.iter().zip(page) {
        assert_eq!((icons_named(asked), logos_named(asked)), (icons.iter().map(String::as_str).collect(), logos.iter().map(String::as_str).collect()), "{asked:?}");
    }
}

/// Four cells, two, then four.
fn cells() -> Vec<Cell> {
    [(0.0, 4), (40.0, 2), (110.0, 4)].into_iter().flat_map(|(top, count)| (0..count).map(move |column| (column as f32 * 40.0, top))).collect()
}

/// goes one cell aside, from the last one back to the first
#[test]
fn an_arrow_aside_goes_round() {
    for (key, at, reached) in [(Key::Right, 1, 2), (Key::Left, 1, 0), (Key::Right, 9, 0), (Key::Left, 0, 9)] {
        assert_eq!(cell_reached(&key, at, &cells()), Some(reached), "{key:?} from {at}");
    }
}

/// goes to the row below or above, the nearest cell of a shorter one, and stays at the edge
#[test]
fn an_arrow_up_or_down_goes_to_the_nearest_cell_of_the_next_row() {
    for (key, at, reached) in [(Key::Down, 1, 5), (Key::Down, 3, 5), (Key::Down, 5, 7), (Key::Up, 9, 5), (Key::Up, 2, 2), (Key::Down, 8, 8)] {
        assert_eq!(cell_reached(&key, at, &cells()), Some(reached), "{key:?} from {at}");
    }
}

/// goes to both ends, and leaves the other keys alone
#[test]
fn home_and_end_go_to_the_ends_and_other_keys_nowhere() {
    assert_eq!(cell_reached(&Key::Home, 5, &cells()), Some(0));
    assert_eq!(cell_reached(&Key::End, 5, &cells()), Some(9));
    assert_eq!(cell_reached(&Key::Tab, 5, &cells()), None);
    assert_eq!(cell_reached(&Key::End, 0, &[]), None, "nothing found: nowhere to go");
}
