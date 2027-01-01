//! A picture of every colour, size, shadow and font of a style, to be looked at beside the page. No window is opened:
//!
//!   cargo run -p snowkite-rune --example theme_plate -- <style> <file.png> [<zoom steps> [<thread font>]]

#[cfg(debug_assertions)]
fn main() -> Result<(), String> {
    use rune::AppSpec;
    use snowkite_core::net::link::{self, Link};
    use snowkite_rune::Snowkite;
    use snowkite_rune::theme::{Choice, dress, dressed, sizes, style};

    const USAGE: &str = "theme_plate <style> <file.png> [<zoom steps> [<thread font>]]";
    let mut given = std::env::args().skip(1);
    let (Some(name), Some(file)) = (given.next(), given.next()) else { return Err(USAGE.into()) };
    if style::built_in(&name).is_none() {
        return Err(format!("no style {name:?}: {}", style::built_ins().collect::<Vec<_>>().join(", ")));
    }
    let steps: i32 = given.next().map_or(Ok(0), |steps| steps.parse()).map_err(|_| USAGE)?;
    let font = given.next().unwrap_or_default();

    // a state with no server behind it
    let (outbox, news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up"))?);
    let mut spec = AppSpec::<Snowkite>::without_init("Plate", (1500.0, 1240.0), |app, cx| {
        dress(app, cx);
        plate::view(app)
    });
    spec.fonts = sizes::FONTS;
    spec.families = sizes::FAMILIES;
    spec.poll = Some(|app, _, tx| {
        let Some(choice) = plate::ASKED.with(std::cell::RefCell::take) else { return false };
        app.look.choose(choice, tx);
        true
    });
    plate::ASKED.set(Some(Choice::read(&serde_json::json!({ "windowStyle": name, "threadFont": font }))));
    let mut snowkite = Snowkite::new(outbox, news, None, None);
    snowkite.look.zoom_by(steps);
    dressed(snowkite, |snowkite| spec.with_state(snowkite)).args(["--snap".to_owned(), file, "--at".to_owned(), "1".to_owned()]).run();
    Ok(())
}

/// Without Rune's headless tools a release build would open a window.
#[cfg(not(debug_assertions))]
fn main() -> Result<(), String> {
    Err("a debug build".to_owned())
}

#[cfg(debug_assertions)]
mod plate {
    use std::cell::RefCell;

    use rune::tok::{Family, TextStyle};
    use rune::{Color, El, Shadow, col, el, row, text};
    use snowkite_rune::Snowkite;
    use snowkite_rune::theme::{Choice, Colors, sizes, tags};

    thread_local! {
        pub static ASKED: RefCell<Option<Choice>> = const { RefCell::new(None) };
    }

    pub fn view(app: &Snowkite) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let card =
            |title: &str| col().padding(12.0).gap(8.0).radius(sizes::RADIUS_LG).border(sizes::BORDER, c.border).child(text(title.to_owned()).font(sizes::HEADING).color(c.text));
        let left = col()
            .w(660.0)
            .gap(sizes::GAP)
            .child(card(&format!("{}: every colour", app.look.choice().name)).linear_gradient(std::f32::consts::PI, theme.work_fill()).child(swatches(c)))
            .child(card("What is written on each surface").fill(c.work).child(surfaces(c)));
        let right = col()
            .grow(1.0)
            .gap(sizes::GAP)
            .child(card("Text and fonts").fill(c.work).child(words(app)))
            .child(card("Radii, shadows, heights").fill(c.work).child(shapes(app)))
            .child(card("Tags, usage, terminal").fill(c.work).child(rows(app)));
        row().w_full().h_full().padding(sizes::GAP).gap(sizes::GAP).fill(c.floor).child(left).child(right)
    }

    fn swatches(c: &Colors) -> El {
        let mut all = c.named();
        // one of each: the same colour has several names
        all.dedup_by(|next, last| next.1 == last.1);
        let mut table = row().gap(8.0);
        for part in all.chunks(all.len().div_ceil(4)) {
            table = table.child(part.iter().fold(col().w(150.0).gap(3.0), |list, (name, color)| {
                list.child(
                    row()
                        .gap(6.0)
                        .child(el().size(26.0, 18.0).radius(sizes::RADIUS_XS).border(1.0, c.line).fill(*color))
                        .child(text(name.trim_start_matches("--").to_owned()).font(sizes::CAPTION).color(c.text_secondary)),
                )
            }));
        }
        table
    }

    fn surfaces(c: &Colors) -> El {
        let grounds = [("floor", c.floor), ("nav", c.nav), ("work", c.work), ("head", c.head), ("field", c.field), ("canvas", c.canvas), ("node", c.node)];
        let inks = [
            ("Text", c.text),
            ("second", c.text_secondary),
            ("muted", c.text_muted),
            ("faint", c.text_faint),
            ("ask", c.permission),
            ("done", c.reply),
            ("work", c.working),
            ("error", c.error),
            ("idle", c.idle),
            ("peer", c.peer),
            ("compact", c.compact),
        ];
        grounds.into_iter().fold(col().gap(4.0), |list, (name, ground)| {
            let line = row().px(10.0).py(5.0).gap(12.0).radius(sizes::RADIUS_SM).border(1.0, c.border).fill(ground).child(text(name).font(sizes::LABEL).color(c.text).w(50.0));
            list.child(inks.into_iter().fold(line, |line, (word, ink)| line.child(text(word).font(sizes::BODY).color(ink))))
        })
    }

    fn words(app: &Snowkite) -> El {
        let c = &app.look.theme.colors;
        let line = |what: &str, style: TextStyle| {
            row()
                .gap(10.0)
                .child(text(what.to_owned()).font(sizes::CAPTION).color(c.text_muted).w(90.0))
                .child(text(format!("Où va l’été ? 0123 {{fi}} => Žluťoučký · {}", style.size)).font(style).color(c.text))
        };
        let named = |name| sizes::READING.family(Family::Named(name));
        [
            ("Caption", sizes::CAPTION),
            ("Label", sizes::LABEL),
            ("Body", sizes::BODY),
            ("Strong", sizes::STRONG),
            ("Reading", sizes::READING),
            ("Heading", sizes::HEADING),
            ("Title", sizes::TITLE),
            ("Code", sizes::CODE),
            ("Inter", named("Inter")),
            ("Jakarta", named("Plus Jakarta Sans")),
            ("Marker", sizes::MARKER),
            ("Thread", app.look.choice().thread_text()),
        ]
        .into_iter()
        .fold(col().gap(3.0), |list, (what, style)| list.child(line(what, style)))
    }

    fn shapes(app: &Snowkite) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let named = |what: String| text(what).font(sizes::CAPTION).color(c.text_muted);
        let tile = |what: String, box_: El| col().gap(6.0).child(box_).child(named(what));
        let radii = [sizes::RADIUS_XS, sizes::RADIUS_SM, sizes::RADIUS_MD, sizes::RADIUS_LG, sizes::RADIUS_XL]
            .into_iter()
            .fold(row().gap(14.0), |list, radius| list.child(tile(format!("{radius}"), el().size(56.0, 40.0).radius(radius).border(1.0, c.line).fill(c.node))));
        let lifted =
            |shadows: &[Shadow]| shadows.iter().fold(el().size(96.0, 48.0).radius(sizes::RADIUS_LG).border(1.0, c.line).fill(c.field), |box_, shadow| box_.box_shadow(*shadow));
        let shadows = [("raised", &theme.raised), ("overlay", &theme.overlay), ("glass", &theme.glass), ("menu", &theme.menu)]
            .into_iter()
            .fold(row().gap(28.0).py(16.0), |list, (what, shadows)| list.child(tile(what.to_owned(), lifted(shadows))));
        let heights = [("small", sizes::HEIGHT_SMALL), ("usual", sizes::HEIGHT), ("field", sizes::CONTROL), ("rail", sizes::HEIGHT_LARGE)].into_iter().fold(
            row().gap(10.0),
            |list, (what, height)| {
                list.child(
                    row().h(height).px(12.0).items_center().radius(sizes::RADIUS_MD).fill(c.accent).child(text(format!("{what} {height}")).font(sizes::LABEL).color(c.accent_text)),
                )
            },
        );
        col().gap(10.0).child(radii).child(shadows).child(heights)
    }

    fn rows(app: &Snowkite) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let dots = |colors: Vec<Color>| colors.into_iter().fold(row().gap(6.0), |list, color| list.child(el().size(22.0, 14.0).radius(3.0).fill(color)));
        let shell = &theme.terminal;
        let screen = shell.ansi.iter().enumerate().fold(row().padding(10.0).gap(6.0).radius(sizes::RADIUS_MD).fill(Color::srgb(shell.background)), |line, (index, color)| {
            line.child(text(format!("{index:02}")).font(sizes::CODE).color(Color::srgb(*color)))
        });
        let screen = screen
            .child(text("$ ls").font(sizes::CODE).color(Color::srgb(shell.foreground)))
            .child(el().size(60.0, 16.0).fill(Color::srgb(shell.selection)))
            .child(el().size(8.0, 16.0).fill(Color::srgb(shell.cursor)));
        col()
            .gap(10.0)
            .child(dots((0..tags::COLORS.len()).map(|hue| theme.tag_swatch(hue)).collect()))
            .child(dots(theme.series().into_iter().chain([c.series_others, c.heat_0, c.heat_1, c.heat_2, c.heat_3, c.heat_4]).collect()))
            .child(screen)
    }
}
