//! A picture of every icon a mod may wear, those the page last gained elsewhere, every logo of a tool in each of its places and a picture the user chose, in
//! one style, to be looked at beside the page. No window is opened:
//!
//!   cargo run -p snowkite-rune --example icon_plate -- <style> <file.png>

#[cfg(debug_assertions)]
fn main() -> Result<(), String> {
    use rune::AppSpec;
    use snowkite_rune::theme::{Choice, sizes, style};

    const USAGE: &str = "icon_plate <style> <file.png>";
    let mut given = std::env::args().skip(1);
    let (Some(name), Some(file)) = (given.next(), given.next()) else { return Err(USAGE.into()) };
    if style::built_in(&name).is_none() {
        return Err(format!("no style {name:?}: {}", style::built_ins().collect::<Vec<_>>().join(", ")));
    }
    let theme = Choice::read(&serde_json::json!({ "windowStyle": name })).theme();
    let mut spec = AppSpec::<plate::Plate>::without_init("Icons", (1340.0, 2200.0), plate::view);
    spec.fonts = sizes::FONTS;
    spec.families = sizes::FAMILIES;
    spec.with_state(plate::Plate::new(theme)).args(["--snap".to_owned(), file, "--at".to_owned(), "1".to_owned()]).run();
    Ok(())
}

/// Without Rune's headless tools a release build would open a window.
#[cfg(not(debug_assertions))]
fn main() -> Result<(), String> {
    Err("a debug build".to_owned())
}

#[cfg(debug_assertions)]
mod plate {
    use rune::{Cx, El, col, row, text};
    use snowkite_rune::icons::search::{icon_label, logo_label, logos_named, mod_icons};
    use snowkite_rune::icons::tools::{Tile, mod_logo, mod_mark, tool_logo};
    use snowkite_rune::icons::{self as i, picture::logo_picture, sized};
    use snowkite_rune::kit::dress;
    use snowkite_rune::theme::{Theme, sizes};

    pub struct Plate {
        theme: Theme,
        /// a picture as the user would choose one, taken from a file
        chosen: String,
    }

    impl Plate {
        pub fn new(theme: Theme) -> Self {
            let chosen = logo_picture(include_bytes!("../../package/icon.png").to_vec()).expect("the app's icon is a picture");
            Self { theme, chosen }
        }
    }

    pub fn view(plate: &Plate, cx: &mut Cx<Plate>) -> El {
        let t = &plate.theme;
        dress(t, cx);
        let c = &t.colors;
        let named = |mark: El, width: f32, label: String| {
            let label = text(label).font(sizes::SMALL).color(c.text_muted).truncate().w_full();
            row().w(width).gap(6.0).items_center().child(mark).child(label)
        };
        let grid = |cells: Vec<El>| row().w_full().flex_wrap().gap(8.0).children(cells);
        let icons = mod_icons().map(|name| named(sized(i::mod_icon(name), 16.0).color(c.text), 112.0, icon_label(name, "fr").to_owned())).collect();
        #[rustfmt::skip]
        let others_of_the_page = [
            i::mods, i::overview, i::official, i::home, i::android_back, i::rotate_device, i::capture, i::tablet, i::appearance, i::elements, i::film, i::place, i::contrast,
            i::text_size, i::quieter, i::open_apps, i::fork, i::forward, i::quote, i::pinch, i::history, i::unread, i::commit, i::rail, i::rail_hide,
        ];
        let page = others_of_the_page.into_iter().map(|icon| icon().color(c.text)).collect();
        let logos = logos_named("").into_iter().map(|name| {
            let marks = row().gap(6.0).items_center().child(tool_logo(Some(name), false, Tile::Normal, t)).child(mod_mark(None, "puzzle", Some(name), 16.0, c.text));
            named(marks, 150.0, logo_label(name))
        });
        let others = [
            ("choisie", tool_logo(Some(&plate.chosen), false, Tile::Large, t)),
            ("stripe", tool_logo(Some("stripe"), false, Tile::Large, t)),
            ("github", tool_logo(Some("github"), false, Tile::Large, t)),
            ("inconnu", tool_logo(Some("unknown"), false, Tile::Normal, t)),
            ("sans logo", tool_logo(None, false, Tile::Normal, t)),
            ("local", tool_logo(None, true, Tile::Normal, t)),
            ("mod", mod_logo(None, "coffee", None, Tile::Normal, t)),
            ("mod Jira", mod_logo(Some("jira"), "coffee", Some("slack"), Tile::Normal, t)),
            ("mod inconnu", mod_logo(None, "coffee", Some("unknown"), Tile::Normal, t)),
        ];
        let others = others.into_iter().map(|(label, tile)| named(tile, 130.0, label.to_owned())).collect();
        col().w_full().h_full().padding(16.0).gap(20.0).fill(c.floor).children([grid(icons), grid(page), grid(logos.collect()), grid(others)])
    }
}
