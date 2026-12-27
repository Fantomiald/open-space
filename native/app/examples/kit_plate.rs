//! A picture of every shared control in every state, in one style, to be looked at beside the page. No window is opened:
//!
//!   cargo run -p snowkite-rune --example kit_plate -- <style> <file.png> [<script.json> [<what is open: dialog, popover, select>]]
//!
//! The script is Rune's (`{"t": 0.2, "type": "move", "key": "name"}`), to point at a control or to give it the keyboard.

#[cfg(debug_assertions)]
fn main() -> Result<(), String> {
    use rune::AppSpec;
    use snowkite_rune::theme::{Choice, sizes, style};

    const USAGE: &str = "kit_plate <style> <file.png> [<script.json> [dialog|popover|select]]";
    let mut given = std::env::args().skip(1);
    let (Some(name), Some(file)) = (given.next(), given.next()) else { return Err(USAGE.into()) };
    if style::built_in(&name).is_none() {
        return Err(format!("no style {name:?}: {}", style::built_ins().collect::<Vec<_>>().join(", ")));
    }
    let script = given.next().filter(|script| script != "-");
    let theme = Choice::read(&serde_json::json!({ "windowStyle": name })).theme();
    let plate = plate::Plate::new(theme, given.next().unwrap_or_default());
    let mut spec = AppSpec::<plate::Plate>::without_init("Controls", plate::SIZE, plate::view);
    spec.fonts = sizes::FONTS;
    spec.families = sizes::FAMILIES;
    let mut args = vec!["--snap".to_owned(), file, "--at".to_owned(), "1.5".to_owned()];
    if let Some(script) = script {
        args.extend(["--script".to_owned(), script]);
    }
    spec.with_state(plate).args(args).run();
    Ok(())
}

/// Without Rune's headless tools a release build would open a window.
#[cfg(not(debug_assertions))]
fn main() -> Result<(), String> {
    Err("a debug build".to_owned())
}

#[cfg(debug_assertions)]
mod plate {
    use rune::{Cx, El, TextEdit, col, row, text};
    use snowkite_rune::icons;
    use snowkite_rune::kit::autosave::Status;
    use snowkite_rune::kit::chart::{Bar, BarChart};
    use snowkite_rune::kit::frames::{Column, PageHead, PanelFrame, Setting, Tab, card, empty, line, table, tabs};
    use snowkite_rune::kit::qr::qr_code;
    use snowkite_rune::kit::shown::{badge, copy_button, copyable, count, kbd, meter, progress, save_note, scrolling_name, skeleton_rows};
    use snowkite_rune::kit::{Button, Choice, Copied, Dialog, Field, NumberField, Opt, Popover, Slider, Tone, Typed, dress, icon_button, over, segmented, select, switch};
    use snowkite_rune::theme::{Theme, sizes};

    pub const SIZE: (f32, f32) = (1440.0, 1000.0);

    pub struct Plate {
        theme: Theme,
        /// what is drawn over the rest
        open: String,
        empty: TextEdit,
        name: TextEdit,
        note: TextEdit,
        typed: Typed,
        copied: Copied,
    }

    impl Plate {
        pub fn new(theme: Theme, open: String) -> Self {
            let edit = |words: &str| TextEdit::new(words);
            let (name, note) = (edit("Zoé"), edit("Relis chaque fichier changé\net dis ce qui manque."));
            Self { theme, open, empty: edit(""), name, note, typed: Typed::default(), copied: Copied::default() }
        }
    }

    pub fn view(plate: &Plate, cx: &mut Cx<Plate>) -> El {
        let t = &plate.theme;
        dress(t, cx);
        let mut layer = vec![];
        let part = |title: &str, body: Vec<El>| card(t).padding(14.0).gap(10.0).child(text(title.to_owned()).font(sizes::STRONG).color(t.colors.text)).children(body);
        let left = col().w(440.0).gap(8.0).children([part("Buttons", buttons(t)), part("Choices", choices(t)), part("Fields", fields(plate, &mut layer))]);
        let middle = col().w(440.0).gap(8.0).children([part("Marks", marks(plate, cx)), part("Settings", settings(t)), part("Chart", vec![chart(t, cx)])]);
        let right = col().grow(1.0).min_w(0.0).gap(8.0).children([part("Frames", frames(t)), part("Loading, empty, code", waiting(t))]);
        if plate.open == "dialog" {
            layer.push(dialog(plate, cx));
        }
        over(row().w_full().h_full().padding(8.0).gap(8.0).items_start().fill(t.colors.floor).children([left, middle, right]), layer)
    }

    fn line_of(children: Vec<El>) -> El {
        row().w_full().gap(8.0).items_center().children(children)
    }

    fn buttons(t: &Theme) -> Vec<El> {
        let all = |end: &str, dress: fn(Button) -> Button| {
            let one = |key: &str, words: &str, tone| dress(Button::new(format!("{key}{end}"), words).tone(tone)).build(t);
            line_of(vec![
                one("primary", "Autoriser", Tone::Primary),
                one("secondary", "Refuser", Tone::Secondary),
                one("quiet", "Toujours", Tone::Quiet),
                one("danger", "Supprimer", Tone::Danger),
                dress(icon_button(format!("icon{end}"), "Fermer", icons::close())).build(t),
            ])
        };
        let with = Button::new("with", "Envoyer").tone(Tone::Primary).icon(icons::check()).after(kbd("⏎", true, t)).build(t);
        let on = Button::new("on", "Épinglé").icon(icons::pin()).pressed(true).build(t);
        let long = Button::new("long", "Autoriser toujours cette commande dans cette session et dans toutes les suivantes").icon(icons::check()).build(t);
        vec![
            all("", |button| button),
            all("-small", Button::small),
            all("-busy", |button| button.busy(true)),
            all("-off", |button| button.disabled(true)),
            line_of(vec![with, on, Button::new("why", "Mettre à jour").refused("Une session travaille").build(t)]),
            long,
        ]
    }

    fn choices(t: &Theme) -> Vec<El> {
        let views = || {
            vec![
                Choice::new("list", "Liste").icon(icons::columns()),
                Choice::new("graph", "Graphe"),
                Choice::new("room", "Salon").count("3", true),
                Choice::new("off", "Absent").disabled(true),
            ]
        };
        vec![
            segmented("views", "Vue", views(), Some(1)).tabs().build(t),
            segmented("views-off", "Vue", views(), Some(1)).disabled(true).build(t),
            line_of(vec![
                switch("sw-on", "Son", true).build(t),
                switch("sw", "Son", false).build(t),
                switch("sw-on-off", "Son", true).disabled(true).build(t),
                switch("sw-off", "Son", false).disabled(true).build(t),
            ]),
            line_of(vec![Slider::new("volume", "Volume", 6.0, 0.0..=10.0).build(t), Slider::new("volume-off", "Volume", 3.0, 0.0..=10.0).disabled(true).build(t)]),
        ]
    }

    fn fields(plate: &Plate, layer: &mut Vec<El>) -> Vec<El> {
        let t = &plate.theme;
        let options = || {
            vec![
                Opt::new("sonnet", "Sonnet").detail("Rapide, pour le travail de tous les jours"),
                Opt::new("opus", "Opus").detail("Le plus capable"),
                Opt::new("old", "Un ancien modèle").group("Retirés").disabled(true),
            ]
        };
        let menu = col().w(200.0).children(["Renommer", "Dupliquer"].map(|words| Button::new(words, words).tone(Tone::Quiet).build(t)));
        let popover = Popover::new("menu", "Session", Button::new("more", "Plus").build(t), plate.open == "popover").from_left().content(move || menu).build(t, layer);
        vec![
            line_of(vec![
                Field::new("name", "Prénom", &plate.name).on_edit(|plate: &mut Plate| &mut plate.name).build(t),
                Field::new("empty", "Recherche", &plate.empty).placeholder("Rechercher").icon(icons::search()).build(t),
            ]),
            line_of(vec![
                Field::new("tall", "Dossier", &plate.name).tall().code().build(t),
                Field::new("name-off", "Prénom", &plate.name).disabled(true).build(t),
                NumberField::new("limit", "Sessions", &plate.typed, None, 1..=40, 12).build(t),
            ]),
            Field::new("wrong", "Prénom", &plate.empty).placeholder("Prénom").error(Some("Donne un prénom")).build(t),
            Field::new("note", "Consigne", &plate.note).rows(3, 6).on_edit(|plate: &mut Plate| &mut plate.note).build(t),
            line_of(vec![
                select("model", "Modèle", options(), Some("opus"), plate.open == "select").build(t, layer),
                select("model-off", "Modèle", options(), Some("sonnet"), false).disabled(true).build(t, layer),
                popover,
            ]),
        ]
    }

    fn marks(plate: &Plate, cx: &mut Cx<Plate>) -> Vec<El> {
        let t = &plate.theme;
        let c = &t.colors;
        let long = scrolling_name("long-name", "Refaire la page des réglages et tout ce qui va avec", sizes::BODY, c.text, true, cx);
        vec![
            line_of(vec![
                badge("/config", None, t),
                badge("terminé", Some(c.reply), t),
                badge("en échec", Some(c.error), t),
                count("4", false, t),
                count("12", true, t),
                kbd("⌘", false, t),
                kbd("K", false, t),
            ]),
            line_of(vec![
                save_note("saving", &Status::Pending, false, t),
                save_note("saved", &Status::Saved, true, t),
                save_note("not-saved", &Status::Blocked("Pas connecté au serveur".into()), false, t),
            ]),
            meter("calm", "Cinq heures", 0.37, t),
            meter("rising", "Semaine", 0.78, t),
            meter("high", "Mois", 0.95, t),
            progress("update", "Mise à jour", Some(0.6), t),
            progress("start", "Mise en route", None, t),
            col().w(180.0).child(long),
            copyable(
                "https://exemple.fr/crochet/une-adresse-bien-trop-longue-pour-sa-case-dans-cette-page",
                false,
                copy_button("copy", "https://exemple.fr", &plate.copied, |plate: &mut Plate| &mut plate.copied),
                t,
            ),
        ]
    }

    fn settings(t: &Theme) -> Vec<El> {
        let words = "Continuer toute seule après une limite d’usage, sans rien demander";
        let rows = [
            Setting::new("resume", words).hint("La session reprend dès que la limite est levée.").control(switch("resume-on", words, true).build(t)).build(t),
            line(t),
            Setting::new("effort", "Effort")
                .badge(badge("/config", None, t))
                .control(segmented("efforts", "Effort", ["low", "medium", "high"].map(|one| Choice::new(one, one)).into(), Some(1)).build(t))
                .flash(true)
                .build(t),
        ];
        vec![col().w_full().children(rows)]
    }

    fn chart(t: &Theme, cx: &mut Cx<Plate>) -> El {
        let series = t.series();
        let day = |at: usize| Bar::new(format!("{at} déc."), vec![(at * 7 % 11) as f64, (at * 5 % 7) as f64, if at.is_multiple_of(3) { 2.0 } else { 0.0 }]);
        let card = |at: usize| col().child(text(format!("{} déc.", at + 1)).font(sizes::STRONG)).child(text("12,40 $").font(sizes::SMALL).color(t.colors.text_muted));
        BarChart::new("cost", "Coût par jour", (1..=24).map(day).collect(), &series, Some(6)).format(|value| format!("{value} $")).describe(card).build(t, cx)
    }

    fn frames(t: &Theme) -> Vec<El> {
        let head = PageHead::new("head", "Relecture du soir", icons::pipeline()).intro("Relit ce qui a changé dans la journée").back(|_: &mut Plate| {});
        let head = head
            .child(Button::new("copy-it", "Dupliquer").build(t))
            .child(icon_button("remove", "Supprimer", icons::remove()).tone(Tone::Danger).build(t))
            .close(|_: &mut Plate| {});
        let shells = vec![Tab::new("a", "zsh"), Tab::new("b", "npm run dev"), Tab::new("c", "un titre de terminal bien trop long pour son onglet")];
        let shells = tabs("shells", "Terminaux", shells, Some(1)).on_close(|_: &mut Plate, _, _| {}).build(t);
        let cell = |words: &str| text(words.to_owned()).font(sizes::BODY).color(t.colors.text).truncate().shrink();
        let rows = [("GITHUB_TOKEN", "là"), ("OPENAI_API_KEY", "manque")].map(|(name, state)| vec![cell(name), cell(state)]).into();
        let panel = PanelFrame::new("panel", "Contexte", "12 fichiers, 34 % du contexte").back(|_: &mut Plate| {}).refresh(|_: &mut Plate| {}).build(cell("src/main.rs"), t);
        vec![head.build(t), row().w_full().child(shells), table("keys", "Clés", &[Column::wide("Nom"), Column::of("État", 120.0)], rows, t), col().w_full().h(110.0).child(panel)]
    }

    fn waiting(t: &Theme) -> Vec<El> {
        let code = qr_code("https://studio.tail0000aa.ts.net/link#made-up-secret", "Relier un téléphone", 192.0, t);
        let empty = empty(icons::pipeline(), "Aucun pipeline", Some("Décris ce qu’il doit faire, ou pars d’un modèle."), t);
        vec![skeleton_rows("wait", "Chargement", 3, Some(36.0), t), row().w_full().items_center().children(code).child(empty)]
    }

    fn dialog(plate: &Plate, cx: &mut Cx<Plate>) -> El {
        let t = &plate.theme;
        let words = text("La session et sa conversation partent à la corbeille. Tu peux la reprendre pendant trente jours.")
            .font(sizes::BODY)
            .color(t.colors.text_secondary)
            .wrap()
            .w_full();
        Dialog::new("sure", "Supprimer « Refaire la page des réglages » ?")
            .child(words)
            .child(Field::new("why", "Pourquoi", &plate.empty).tall().placeholder("Pourquoi (facultatif)").on_edit(|plate: &mut Plate| &mut plate.empty).build(t))
            .actions([Button::new("no", "Annuler").build(t), Button::new("yes", "Supprimer").tone(Tone::Danger).build(t)])
            .on_close(|_: &mut Plate, _| {})
            .build(t, cx.window_size())
    }
}
