//! The window styles (`src/command/StylePicker.tsx`): those Snowkite comes with, their colours changed or not, and the
//! user's own. What is chosen shows at once, before it is saved.

use std::collections::BTreeMap;
use std::path::Path;

use rune::theme::srgb_encode;
use rune::{Color, Cursor, Cx, El, FileDialogOptions, Key, Tx, col, el, row, text};
use rune_kit::headless::{ColorPickerLabel, Hsv};
use rune_kit::{ColorPicker, Kit, headless};
use snowkite_core::protocol::{CustomStyle, Preferences, SavedStyle, WindowStyle};
use snowkite_core::rules::custom_style::{CUSTOM_STYLE_KEYS, MAX_SAVED_STYLES, MAX_STYLE_NAME, style_name};
use snowkite_core::rules::js;
use snowkite_core::words::{language, t};

use super::look::{NARROW, PHONE, heavier};
use super::{Page, change};
use crate::kit::shown::badge;
use crate::kit::tiles;
use crate::kit::{Button, Choice, Create, Field, Popover, Tile, Tone, dot, icon_button, ring, segmented};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::style::{Style, built_in, built_ins};
use crate::theme::{self, Colors, Theme, files, sizes};
use crate::{Snowkite, icons};

const CLASSIC: &str = "classic";
const HIGH: f32 = 66.0;
/// The narrowest a style is.
const LEAST: f32 = 104.0;
const CUSTOM: &str = "custom";
/// Before the id of a style of the user's own: it may bear the name of one Snowkite comes with.
const OWN: &str = "own-";

const GROUPS: [(&str, &[&str]); 3] = [
    ("surfaces", &["floor", "nav", "work", "head", "field", "canvas", "node"]),
    ("text", &["secondary", "accentText", "focus"]),
    ("states", &["permission", "reply", "working", "error", "idle", "peer", "compact"]),
];

fn hex(color: Color) -> String {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| (srgb_encode(channel) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The colours of a style as the settings hold them.
fn custom_of(style: &Style) -> CustomStyle {
    let said = |color: crate::theme::style::Rgb| format!("#{:06x}", color.packed());
    let more: BTreeMap<String, String> = style.more.iter().map(|(key, color)| ((*key).to_owned(), said(*color))).collect();
    CustomStyle {
        bg: said(style.bg),
        surface: said(style.surface),
        border: said(style.border),
        text: said(style.text),
        muted: said(style.muted),
        accent: said(style.accent),
        more: (!more.is_empty()).then_some(more),
    }
}

fn is_custom(now: &Preferences) -> bool {
    now.window_style.as_ref().is_some_and(|style| style.as_str() == CUSTOM)
}

/// The user's own style shown, none for one Snowkite comes with.
fn saved(now: &Preferences) -> Option<&SavedStyle> {
    let id = now.custom_style_id.as_deref().filter(|_| is_custom(now))?;
    now.custom_styles.iter().flatten().find(|style| style.id == id)
}

/// The style shown that Snowkite comes with, none for one of the user's.
fn shipped(now: &Preferences) -> Option<&str> {
    let name = now.window_style.as_ref().map(WindowStyle::as_str).filter(|name| !name.is_empty()).unwrap_or(CLASSIC);
    (name != CUSTOM).then_some(name)
}

fn changed_colors<'a>(now: &'a Preferences, name: &str) -> Option<&'a CustomStyle> {
    now.style_overrides.as_ref()?.get(name)
}

fn colors_of(now: &Preferences) -> CustomStyle {
    if let Some(own) = saved(now) {
        return own.colors.clone();
    }
    let name = shipped(now).unwrap_or(CLASSIC);
    changed_colors(now, name).cloned().or_else(|| built_in(name).map(|style| custom_of(&style))).unwrap_or_default()
}

/// The theme a style gives, as the window would show it.
fn theme_of(name: &str, colors: Option<&CustomStyle>) -> Theme {
    let written = colors.map(|colors| serde_json::json!(colors));
    let chosen = if name == CUSTOM {
        serde_json::json!({ "windowStyle": CUSTOM, "customStyleId": "shown", "customStyles": [{ "id": "shown", "colors": written }] })
    } else {
        serde_json::json!({ "windowStyle": name, "styleOverrides": written.map(|colors| serde_json::json!({ name: colors })) })
    };
    theme::Choice::read(&chosen).theme()
}

/// Changes the draft, and shows the style it now has.
pub(super) fn restyle(app: &mut Snowkite, tx: &mut Tx, edit: impl FnOnce(&mut Preferences)) {
    change(app, tx, edit);
    if let Some(chosen) = super::draft(app).and_then(|now| serde_json::to_value(now).ok()) {
        app.look.choose(theme::Choice::read(&chosen), tx);
    }
    let name = super::draft(app).and_then(saved).map(|own| own.name.clone()).unwrap_or_default();
    if app.settings.fields.style_name.text.trim() != name {
        app.settings.fields.style_name.replace_text(&name);
    }
}

/// A new style of the user's, from the colours given, else from those shown.
fn create(app: &mut Snowkite, tx: &mut Tx, base: &str, from: Option<CustomStyle>) {
    let id = format!("style-{}", js::random_id(12));
    restyle(app, tx, |now| {
        let colors = from.unwrap_or_else(|| colors_of(now));
        let own = now.custom_styles.get_or_insert_default();
        if own.len() >= MAX_SAVED_STYLES {
            return;
        }
        let names = std::iter::once(style_name(base)).chain((2..).map(|number| style_name(&format!("{base} {number}"))));
        let name = names.into_iter().find(|name| own.iter().all(|style| style.name != *name)).unwrap_or_default();
        own.push(SavedStyle { id: id.clone(), name, colors });
        (now.custom_style_id, now.window_style) = (Some(id), Some(WindowStyle::Custom));
    });
    app.settings.fields.light_styles = None;
}

/// A new style from the theme of a file.
pub(super) fn bring(app: &mut Snowkite, path: &Path, tx: &mut Tx) {
    let small = std::fs::metadata(path).is_ok_and(|about| about.is_file() && about.len() <= files::MAX_BYTES);
    let text = small.then(|| std::fs::read_to_string(path).ok()).flatten();
    let theme = text.and_then(|text| files::read(&text, &path.file_name().unwrap_or_default().to_string_lossy()));
    app.settings.unread_theme = theme.is_none();
    if let Some((name, colors)) = theme {
        create(app, tx, &name, Some(colors));
    }
}

fn remove(app: &mut Snowkite, tx: &mut Tx) {
    restyle(app, tx, |now| {
        let id = saved(now).map(|own| own.id.clone());
        now.custom_styles.iter_mut().for_each(|styles| styles.retain(|style| Some(&style.id) != id.as_ref()));
        (now.custom_style_id, now.window_style) = (None, Some(WindowStyle::Classic));
    });
}

fn reset(app: &mut Snowkite, tx: &mut Tx) {
    restyle(app, tx, |now| {
        let name = shipped(now).unwrap_or(CLASSIC).to_owned();
        now.style_overrides.iter_mut().for_each(|all| drop(all.remove(&name)));
    });
}

fn recolor(app: &mut Snowkite, tx: &mut Tx, key: &str, value: String) {
    restyle(app, tx, |now| {
        let mut colors = colors_of(now);
        match key {
            "bg" => colors.bg = value,
            "surface" => colors.surface = value,
            "border" => colors.border = value,
            "text" => colors.text = value,
            "muted" => colors.muted = value,
            "accent" => colors.accent = value,
            _ => drop(colors.more.get_or_insert_default().insert(key.to_owned(), value)),
        }
        if is_custom(now) {
            let id = now.custom_style_id.clone();
            if let Some(own) = now.custom_styles.iter_mut().flatten().find(|style| Some(&style.id) == id.as_ref()) {
                own.colors = colors;
            }
        } else {
            let name = shipped(now).unwrap_or(CLASSIC).to_owned();
            now.style_overrides.get_or_insert_default().insert(name, colors);
        }
    });
}

fn rename(app: &mut Snowkite, tx: &mut Tx) {
    let typed = app.settings.fields.style_name.text.clone();
    let cut = js::head(&typed, MAX_STYLE_NAME);
    if cut != typed {
        app.settings.fields.style_name.replace_text(&cut);
    }
    let name = style_name(&cut);
    if !name.is_empty() {
        change(app, tx, |now| {
            let id = now.custom_style_id.clone();
            if let Some(own) = now.custom_styles.iter_mut().flatten().find(|style| Some(&style.id) == id.as_ref()) {
                own.name = name;
            }
        });
    }
}

/// A window in small, in the colours of a style.
fn preview(shown: &Colors) -> El {
    let line = |width: f32, color| el().w_frac(width).h(3.0).radius(1.5).fill(color);
    let pill = row().w_full().justify_end().child(el().w_frac(0.34).h(9.0).radius(4.5).fill(shown.accent));
    let body = col().w_full().h_full().gap(5.0).px(7.0).py(8.0).child(line(0.8, shown.text)).child(line(0.55, shown.text_muted)).child(el().grow(1.0)).child(pill);
    let frame = el().grow(1.0).min_w(0.0).h_full().radius(5.0).clip_rounded(5.0).fill(shown.canvas).border(1.0, shown.border).child(body);
    let side = col().w_frac(0.2).h_full().py(7.0).gap(5.0).child(line(1.0, shown.text_muted)).child(line(0.7, shown.line)).child(line(0.85, shown.line));
    row().w_full().h_full().padding(5.0).gap(6.0).fill(shown.floor).child(el().w(0.0)).child(side).child(frame)
}

struct Offered<'a> {
    id: String,
    name: &'a str,
    on: bool,
    edited: bool,
    picture: El,
}

/// One of the styles, as a choice among them.
fn offered(one: Offered, size: (f32, f32), theme: &Theme) -> headless::RadioItem {
    let words = &t().settings.prefs.rows.window_style;
    let dot = one.edited.then(|| dot(theme.colors.accent));
    let said = if one.edited { format!("{} · {}", one.name, words.edited) } else { one.name.to_owned() };
    let tile = Tile::new(format!("style-{}", one.id), one.name, size).on(one.on).after(dot).help(one.edited.then(|| said.clone())).picture([one.picture]);
    tile.choice(one.id, said, theme)
}

/// One colour: its button opens the picker.
fn swatch(page: &mut Page, key: &'static str, label: &str, value: &str, small: bool) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let shown = Hsv::from_hex(value).unwrap_or_default();
    let side = if small { 16.0 } else { 24.0 };
    let tile = el().size(side, side).radius(sizes::RADIUS_SM).fill(shown.to_color()).border(1.0, c.tint_3);
    let name = text(label.to_owned()).key("words").font(sizes::SMALL.lh(16.0)).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let code = text(value.to_uppercase()).font(sizes::CAPTION.mono().lh(16.0)).color(c.text_muted).a11y_hidden();
    let body = row().key(format!("color-{key}")).w_full().gap(8.0).items_center().cursor(Cursor::Pointer).child(tile).child(name).child(code);
    let body = body.help_when_descendant_truncated("words", label.to_owned(), None);
    let body = if small {
        body.h(28.0).px(6.0).radius(sizes::RADIUS_SM).hover_fill(c.tint_1)
    } else {
        body.h(36.0).pl(6.0).pr(10.0).radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).hover_border(c.tint_3)
    };
    let (from, id) = (value.to_owned(), format!("color-{key}"));
    let toggle = move |app: &mut Snowkite, _: &mut Tx| {
        let fields = &mut app.settings.fields;
        if fields.open.as_deref() == Some(&id) {
            fields.open = None;
            return;
        }
        // the hue of a grey is kept here while it is dragged: the colour written has none
        fields.hsv = Hsv::from_hex(&from).unwrap_or_default();
        fields.hex.replace_text(&from);
        fields.open = Some(id.clone());
    };
    let button = headless::Button::new(ring(body, theme)).label(format!("{label}, {value}")).on_press(toggle).build();
    let open = page.is_open(&format!("color-{key}"));
    let (fields, light, named) = (&page.app.settings.fields, theme.light, label.to_owned());
    let content = move || picker(key, named, fields.hsv, &fields.hex, light);
    let popover = Popover::new(&format!("color-{key}-picker"), label, button, open).from_left().padding(12.0).content(content);
    popover.on_close(|app: &mut Snowkite, _: &mut Tx| app.settings.fields.open = None).build(theme, &mut page.layer)
}

fn picker(key: &'static str, name: String, hsv: Hsv, edit: &rune::TextEdit, light: bool) -> El {
    let french = language() == "fr";
    let said = move |label: ColorPickerLabel| {
        Some(match label {
            ColorPickerLabel::Square => (if french { "Saturation et luminosité" } else { "Saturation and brightness" }).to_owned(),
            ColorPickerLabel::SquareValue { saturation, brightness } if french => format!("Saturation {saturation} %, luminosité {brightness} %"),
            ColorPickerLabel::Hue if french => "Teinte".to_owned(),
            _ => return None,
        })
    };
    let set = move |app: &mut Snowkite, hsv: Hsv, tx: &mut Tx| {
        app.settings.fields.hsv = hsv;
        recolor(app, tx, key, hsv.hex());
    };
    ColorPicker::new(hsv).label(name).labels(said).size(216.0, 136.0).on_change(set).hex_field(edit, |app: &mut Snowkite| &mut app.settings.fields.hex).build(&Kit::neutral(!light))
}

/// `cells` in as many columns, each as wide as the others.
fn grid(cells: Vec<El>, columns: usize, row_gap: f32, gap: f32) -> El {
    let mut lines = col().w_full().gap(row_gap);
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        let line = (0..columns).map(|_| col().grow(1.0).flex_basis(0.0).min_w(0.0).children(cells.next()));
        lines = lines.child(row().w_full().gap(gap).items_start().children(line.collect::<Vec<_>>()));
    }
    lines
}

pub fn view(page: &mut Page, cx: &Cx<Snowkite>) -> El {
    let room = cx.layout_size("styles").map_or(page.room, |[width, _]| width);
    let choices = choices(page, room);
    let lists = (page.width <= PHONE).then(|| row().w_full().justify_between().items_center().child(shades(page)).child(import(page)));
    col().key("styles").w_full().gap(16.0).children(lists).child(choices).child(el().w_full().h(1.0).fill(page.theme.colors.tint_2)).child(editor(page))
}

/// Whether the light styles are those listed.
fn lists_light(page: &Page) -> bool {
    page.app.settings.fields.light_styles.unwrap_or(page.theme.light)
}

/// The dark styles or the light ones, and what adds one: at the right of the title of the group. On a phone only the
/// button that creates fits there, the rest is over the styles.
pub(super) fn tools(page: &Page) -> El {
    let theme = page.theme;
    let words = &t().settings.prefs.rows.window_style;
    let full = page.now.custom_styles.as_ref().is_some_and(|own| own.len() >= MAX_SAVED_STYLES);
    let new = Create::new("style-new", words.new).disabled(full).help(if full { words.full } else { words.new_hint });
    let new = new.on_press(
        |app: &mut Snowkite, tx: &mut Tx| {
            create(app, tx, t().settings.prefs.rows.window_style.new_name, None);
            app.settings.fields.recolors = true;
        },
        theme,
    );
    let beside = (page.width > PHONE).then(|| [shades(page), import(page)]);
    row().gap(6.0).items_center().children(beside.into_iter().flatten()).child(new)
}

/// To add one from a file.
fn import(page: &Page) -> El {
    let words = &t().settings.prefs.rows.window_style;
    let full = page.now.custom_styles.as_ref().is_some_and(|own| own.len() >= MAX_SAVED_STYLES);
    let import = Button::new("style-import", words.import).tone(Tone::Quiet).disabled(full).help(if full { words.full } else { words.import_hint });
    let import = import.on_press(|_: &mut Snowkite, tx: &mut Tx| {
        tx.open_file(FileDialogOptions::default(), |app: &mut Snowkite, chosen, tx| match chosen {
            Ok(Some(path)) => bring(app, &path, tx),
            Ok(None) => {}
            Err(error) => app.warn(&error.to_string(), tx),
        });
    });
    import.build(page.theme).label(words.import_hint)
}

fn shades(page: &Page) -> El {
    let words = &t().settings.prefs.rows.window_style;
    let choices = vec![Choice::new("dark", words.shades.dark), Choice::new("light", words.shades.light)];
    let choice = segmented("style-shades", words.title, choices, Some(usize::from(lists_light(page))));
    choice.on_choose(|app: &mut Snowkite, at, _: &mut Tx| app.settings.fields.light_styles = Some(at == 1)).build(page.theme)
}

fn choices(page: &Page, room: f32) -> El {
    let (theme, now) = (page.theme, page.now);
    let words = &t().settings.prefs.rows.window_style;
    let size = (tiles::width(room, LEAST), HIGH);
    let light = lists_light(page);
    let own = now.custom_styles.as_deref().unwrap_or_default();
    let chosen = saved(now).map(|style| style.id.as_str());
    let mut items = vec![];
    for name in built_ins() {
        let changed = changed_colors(now, name);
        let (on, shown) = (shipped(now) == Some(name), theme_of(name, changed));
        if shown.light != light {
            continue;
        }
        let one = Offered { id: name.to_owned(), name: words.options.get(name).unwrap_or(name), on, edited: changed.is_some(), picture: preview(&shown.colors) };
        items.push((on, offered(one, size, theme)));
    }
    for style in own {
        let on = chosen == Some(style.id.as_str());
        let shown = theme_of(CUSTOM, Some(&style.colors));
        if shown.light != light {
            continue;
        }
        let picture = preview(&shown.colors);
        items.push((on, offered(Offered { id: format!("{OWN}{}", style.id), name: &style.name, on, edited: false, picture }, size, theme)));
    }
    let on = items.iter().position(|(on, _)| *on);
    let choose = |app: &mut Snowkite, _: usize, id: &str, tx: &mut Tx| {
        let (style, own) = match id.strip_prefix(OWN) {
            Some(own) => (WindowStyle::Custom, Some(own.to_owned())),
            None => (WindowStyle::from(id), None),
        };
        restyle(app, tx, |now| {
            now.window_style = Some(style);
            now.custom_style_id = own.or(now.custom_style_id.take());
        });
    };
    let group = headless::RadioGroup::new("style-choices").label(words.title).no_focus_follows().selected_opt(on).items(items.into_iter().map(|(_, item)| item));
    let group = group.on_select_tx(choose).container(tiles::container()).build();

    let c = &theme.colors;
    let trouble = page.app.settings.unread_theme.then(|| text(words.unreadable).key("style-trouble").role("alert").font(sizes::SMALL).color(c.error).wrap().w_full());
    col().w_full().gap(12.0).child(group).children(trouble)
}

fn editor(page: &mut Page) -> El {
    let (theme, now) = (page.theme, page.now);
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.window_style;
    let colors = colors_of(now);
    let own = saved(now);
    let changed = shipped(now).is_some_and(|name| changed_colors(now, name).is_some());
    let name = own.map_or_else(|| words.options.get(shipped(now).unwrap_or(CLASSIC)).unwrap_or_default().to_owned(), |own| own.name.clone());

    let changes = page.app.settings.fields.recolors;
    let title = if own.is_some() && changes {
        let field = Field::new("style-name", words.name, &page.app.settings.fields.style_name).on_edit(|app: &mut Snowkite| &mut app.settings.fields.style_name);
        let field = field.on_change(rename).on_blur(|app: &mut Snowkite, _: &mut Tx| {
            let name = super::draft(app).and_then(saved).map(|own| own.name.clone()).unwrap_or_default();
            app.settings.fields.style_name.replace_text(&name);
        });
        let field = field.on_key(|_: &mut Snowkite, event, tx| {
            let leaves = event.key == Key::Escape;
            if leaves {
                tx.blur();
            }
            leaves
        });
        col().grow(1.0).min_w(0.0).child(field.build(theme))
    } else {
        let title = text((words.colors_of)(&name)).font(sizes::STRONG).color(c.text).truncate().shrink();
        row().grow(1.0).min_w(0.0).gap(8.0).items_center().child(title).children(changed.then(|| badge(words.edited, Some(c.accent), theme)))
    };
    let full = now.custom_styles.as_ref().is_some_and(|own| own.len() >= MAX_SAVED_STYLES);
    let copy = (words.copy_of)(&name);
    let duplicate =
        icon_button("style-duplicate", words.duplicate, icons::duplicate()).disabled(full).on_press(move |app: &mut Snowkite, tx: &mut Tx| create(app, tx, &copy, None));
    let turn = Button::new("style-colors", if changes { words.done } else { words.change });
    let turn = turn.on_press(|app: &mut Snowkite, _: &mut Tx| app.settings.fields.recolors ^= true).build(theme).expanded(changes);
    let mut head = row().w_full().min_h(28.0).gap(4.0).items_center().child(title);
    let six = [&colors.bg, &colors.surface, &colors.border, &colors.text, &colors.muted, &colors.accent];
    if !changes {
        let dots = six.map(|value| el().size(18.0, 18.0).radius(9.0).fill(Hsv::from_hex(value).unwrap_or_default().to_color()).border(1.0, c.tint_4).ml(-5.0));
        return head.child(row().pr(8.0).children(dots).a11y_hidden()).child(turn);
    }
    if changed {
        head = head.child(Button::new("style-reset", words.reset).icon(icons::reset()).on_press(reset).build(theme));
    }
    head = head.child(duplicate.build(theme));
    if own.is_some() {
        head =
            head.child(sure::bin("style-remove", words.remove, Ask::new((t().common.sure.delete)(&name), t().common.sure.delete_yes).said(t().common.sure.style), remove, theme));
    }

    let head = head.child(turn.ml(4.0));
    let main: Vec<El> = CUSTOM_STYLE_KEYS.into_iter().zip(six).map(|(key, value)| swatch(page, key, words.colors.get(key).unwrap_or(key), value, false)).collect();
    let columns = if page.width <= PHONE {
        1
    } else if page.width <= NARROW {
        2
    } else {
        3
    };
    let mut body = col().w_full().gap(12.0).child(head).child(grid(main, columns, 8.0, 24.0));
    let more = page.app.settings.fields.more_colors;
    if more {
        let shown: BTreeMap<&str, Color> = {
            let name = if own.is_some() { CUSTOM } else { shipped(now).unwrap_or(CLASSIC) };
            let c = theme_of(name, Some(&colors)).colors;
            let all = [
                ("floor", c.floor),
                ("nav", c.nav),
                ("work", c.work),
                ("head", c.head),
                ("field", c.field),
                ("canvas", c.canvas),
                ("node", c.node),
                ("secondary", c.text_secondary),
                ("accentText", c.accent_text),
                ("focus", c.focus),
                ("permission", c.permission),
                ("reply", c.reply),
                ("working", c.working),
                ("error", c.error),
                ("idle", c.idle),
                ("peer", c.peer),
                ("compact", c.compact),
            ];
            all.into_iter().collect()
        };
        let mut groups = vec![];
        for (group, keys) in GROUPS {
            let title = text(words.groups.get(group).unwrap_or_default()).font(heavier(sizes::CAPTION, sizes::MEDIUM)).color(c.text_muted);
            let mut list = col().w_full().gap(2.0).child(row().px(6.0).pb(4.0).child(title));
            for key in keys {
                let given = colors.more.as_ref().and_then(|more| more.get(*key)).cloned();
                let value = given.or_else(|| shown.get(key).map(|color| hex(*color))).unwrap_or_default();
                list = list.child(swatch(page, key, words.more_colors.get(key).unwrap_or(key), &value, true));
            }
            groups.push(list);
        }
        body = body.child(grid(groups, if page.width <= NARROW { 1 } else { 3 }, 16.0, 24.0).pt(4.0));
    }
    let chevron = if more { icons::chevron_up() } else { icons::chevron_down() };
    let fold = Button::new("style-more", if more { words.less } else { words.more }).tone(Tone::Quiet).icon(chevron).flush();
    let fold = fold.on_press(|app: &mut Snowkite, _: &mut Tx| app.settings.fields.more_colors ^= true).build(theme).expanded(more);
    body.child(row().child(fold))
}
