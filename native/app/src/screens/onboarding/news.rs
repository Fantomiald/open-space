//! What the last version brings, once after an update or when asked for, and the versions before it
//! (`src/command/WhatsNewDialog.tsx`).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use rune::{Cursor, Cx, El, ScrollSpec, Shadow, SurfaceFit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::json;
use snowkite_core::state::accounts::whats_new::{MinorNotes, RELEASES, capture_of, parse_changelog, release_to_show};
use snowkite_core::state::desk::{Click, SettingsSection};
use snowkite_core::state::{Change, store};
use snowkite_core::words::t;

use super::version;
use crate::desktop::files::open_link;
use crate::kit::{Button, Dialog, Tone, dot, icon_button, ring};
use crate::screens::shared::media::picture;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The version the news were last closed on, under the page's key.
pub const SEEN: &str = "whats-new";
const RELEASES_PAGE: &str = "https://github.com/Fantomiald/snowkite/releases";
const WIDTH: f32 = 704.0;
const NARROW: f32 = 640.0;
const PADDING: f32 = 24.0;

const KICKER: TextStyle = TextStyle { weight: sizes::SEMIBOLD, ..sizes::LABEL };
const NAME: TextStyle = TextStyle { weight: sizes::MEDIUM, ..sizes::BODY };

#[derive(Default)]
pub struct News {
    /// looked for once a start
    looked: bool,
    /// they came by themselves
    fresh: bool,
    history: bool,
    /// the versions of the history opened or closed by hand
    folds: BTreeMap<String, bool>,
}

/// Where an item leads.
struct Action {
    name: &'static str,
    opens: fn(&mut Click),
}

struct Item {
    id: &'static str,
    icon: El,
    title: &'static str,
    text: &'static str,
    action: Option<Action>,
}

struct Release {
    title: &'static str,
    /// the first is what the picture shows
    items: Vec<Item>,
}

/// A release of `RELEASES`: the last one only.
fn told(release: &str) -> Option<Release> {
    let words = &t().showcase.whats_new;
    let news = &words.releases._3_4;
    let items = &news.items;
    let notch = Action { name: words.actions.notch, opens: |desk| desk.open_settings(true, Some(SettingsSection::General), Some("notch")) };
    let memory = Action { name: words.actions.memory, opens: |desk| desk.open_settings(true, Some(SettingsSection::Memory), None) };
    let pipelines = Action { name: words.actions.pipelines, opens: |desk| desk.open_teams(true, None) };
    (release == "3.4").then(|| Release {
        title: news.title,
        items: vec![
            Item { id: "notch", icon: icons::mac_apps(), title: items.notch.title, text: items.notch.text, action: Some(notch) },
            Item { id: "memory", icon: icons::notes(), title: items.memory.title, text: items.memory.text, action: Some(memory) },
            Item { id: "recruit", icon: icons::pipeline(), title: items.recruit.title, text: items.recruit.text, action: Some(pipelines) },
            Item { id: "icon", icon: icons::palette(), title: items.icon.title, text: items.icon.text, action: None },
            Item { id: "blocks", icon: icons::columns(), title: items.blocks.title, text: items.blocks.text, action: None },
        ],
    })
}

/// Opens them by themselves, once, where it can be remembered that they were read.
pub fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
    if app.onboarding.news.looked
        || app.onboarding.quiet()
        || app.memory.is_none()
        || app.part.is_some()
        || !matches!(change, Change::Store(store::Change::Server | store::Change::Preferences))
    {
        return;
    }
    if app.state.store.preferences().is_none() || !app.state.store.onboarded() {
        return;
    }
    app.onboarding.news.looked = true;
    let seen = app.state.desk.kept(SEEN).and_then(serde_json::Value::as_str);
    if release_to_show(version(), seen, &RELEASES).is_some() {
        app.onboarding.news.fresh = true;
        app.act(tx, |desk| desk.open_whats_new(true));
    }
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.onboarding.news = News { looked: true, ..News::default() };
    app.act(tx, |desk| {
        desk.keep(SEEN, json!(version()));
        desk.open_whats_new(false);
    });
}

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if !app.state.desk.ui().whats_new_open {
        return None;
    }
    let name = release_to_show(version(), None, &RELEASES)?;
    let release = told(name)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().showcase.whats_new;
    let (width, height) = cx.window_size();
    let narrow = width <= NARROW;
    let history = app.onboarding.news.history;

    let shut = icon_button("news-close", words.close, icons::close()).on_press(close).build(theme);
    let body = if history {
        let back = icon_button("news-back", words.back, icons::back()).on_press(|app: &mut Snowkite, _: &mut Tx| app.onboarding.news.history = false).build(theme);
        let title = text(words.history).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).role("heading");
        let bar = row().w_full().h(48.0).pl(8.0).pr(52.0).gap(8.0).items_center().child(back).child(title);
        col().child(bar).child(el().w_full().h(1.0).fill(c.tint_2)).child(scrolled("news-versions", 4.0, narrow, versions(app, name, release.title, theme)))
    } else {
        scrolled("news-release", 16.0, narrow, news(app, name, release, narrow, theme))
    };
    let left = if history {
        let link = |_: &mut Snowkite, tx: &mut Tx| {
            open_link(RELEASES_PAGE, tx);
        };
        Button::new("news-github", words.on_git_hub)
            .tone(Tone::Quiet)
            .after(icons::sized(icons::external_link(), sizes::ICON_SM).color(c.text_secondary))
            .on_press(link)
            .build(theme)
            .role("link")
    } else {
        Button::new("news-history", words.history).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| app.onboarding.news.history = true).build(theme)
    };
    let done = Button::new("news-done", words.close).tone(Tone::Primary).on_press(close).build(theme).autofocus();
    let foot = row().w_full().px(if narrow { 16.0 } else { PADDING }).py(12.0).gap(8.0).items_center().justify_between().child(left).child(done);
    let shut = if history {
        row().pin(None, Some(10.0), Some(12.0), None).child(shut)
    } else {
        let shadow = Shadow { x: 0.0, y: 4.0, blur: 12.0, spread: 0.0, color: c.shade_2, inset: false };
        row().pin(None, Some(24.0), Some(28.0), None).radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line).box_shadow(shadow).child(shut)
    };
    let whole = col().w_full().min_h(0.0).shrink().child(body.w_full().min_h(0.0).shrink()).child(el().w_full().h(1.0).fill(c.tint_2)).child(foot).child(shut);
    Some(Dialog::new("news", words.title).bare(WIDTH, None).child(whole).on_close(close).build(theme, (width, height)))
}

fn scrolled(key: &str, top: f32, narrow: bool, body: El) -> El {
    let side = if narrow { 16.0 } else { PADDING };
    col().key(key.to_owned()).w_full().min_h(0.0).shrink().scroll(ScrollSpec::default()).child(body.w_full().pt(top).px(side).pb(PADDING))
}

fn action(id: &str, action: &Action) -> (String, impl Fn(&mut Snowkite, &mut Tx) + 'static) {
    let opens = action.opens;
    (format!("news-action-{id}"), move |app: &mut Snowkite, tx: &mut Tx| {
        close(app, tx);
        // where it leads is not behind the settings it may have been opened from
        app.act(tx, |desk| desk.open_settings(false, None, None));
        app.act(tx, opens);
    })
}

fn news(app: &Snowkite, name: &str, release: Release, narrow: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().showcase.whats_new;
    let mut items = release.items.into_iter();
    let Some(lead) = items.next() else { return col() };
    let shot = picture(app, &capture_of(name), lead.title, SurfaceFit::Fill);
    let shot = el().w_full().aspect_ratio(16.0 / 9.0).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.line).children(shot);

    let mut kicker = row().gap(8.0).items_center();
    if app.onboarding.news.fresh {
        let new = row().gap(6.0).items_center().child(dot(c.working)).child(text(words.fresh).font(KICKER).color(c.working));
        kicker = kicker.child(new);
    }
    kicker = kicker.child(text((words.kicker)(name)).font(KICKER).color(c.text_muted));
    let title = text(release.title).font(TextStyle::new(sizes::TEXT_XL, sizes::SEMIBOLD).lh(25.0).tracking(-0.3)).color(c.text).wrap().role("heading");
    let mut head = col().w_full().items_start().gap(6.0).child(kicker).child(title).child(text(lead.text).font(sizes::READING).color(c.text_secondary).wrap());
    if let Some(one) = &lead.action {
        let (key, press) = action(lead.id, one);
        head = head.child(col().pt(4.0).child(Button::new(key, one.name).on_press(press).build(theme)));
    }

    let mut lines: Vec<Vec<El>> = vec![];
    for item in items {
        let tile = el().size(28.0, 28.0).center().radius(sizes::RADIUS_SM).fill(c.tint_1).border(1.0, c.line).shrink_by(0.0);
        let tile = tile.child(icons::sized(item.icon, sizes::ICON_SM).color(c.text_secondary)).a11y_hidden();
        let mut said = col().grow(1.0).min_w(0.0).items_start().child(text(item.title).font(NAME).color(c.text).wrap());
        said = said.child(text(item.text).font(TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(17.4)).color(c.text_muted).wrap().pt(2.0));
        if let Some(one) = &item.action {
            let (key, press) = action(item.id, one);
            let link = row().gap(4.0).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).child(text(one.name).font(sizes::LABEL).color(c.text).a11y_hidden());
            let link = link.child(icons::sized(icons::chevron_right(), sizes::ICON_XS).color(c.text_muted));
            said = said.child(col().pt(6.0).child(headless::Button::new(ring(link, theme).key(key)).label(one.name).on_press(press).build()));
        }
        let card = row().role("listitem").grow(1.0).flex_basis(0.0).min_w(0.0).gap(10.0).items_start().padding(12.0).radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2);
        let card = card.child(tile).child(said);
        match lines.last_mut().filter(|line| line.len() < if narrow { 1 } else { 2 }) {
            Some(line) => line.push(card),
            None => lines.push(vec![card]),
        }
    }
    let items = col().role("list").w_full().gap(8.0).children(lines.into_iter().map(|line| row().w_full().gap(8.0).items_stretch().children(line)));
    col().gap(16.0).child(shot).child(head).child(items)
}

/// The changelog, the versions of a minor together, the last one open.
fn versions(app: &Snowkite, release: &str, title: &'static str, theme: &Theme) -> El {
    static NOTES: LazyLock<Vec<MinorNotes>> = LazyLock::new(|| parse_changelog(include_str!("../../../../../CHANGELOG.md"), Some(version())));
    let c = &theme.colors;
    let versions = NOTES.iter().enumerate().map(|(at, notes)| {
        let minor = notes.minor.as_str();
        let open = app.onboarding.news.folds.get(minor).copied().unwrap_or(at == 0);
        let chevron = icons::sized(icons::chevron_right(), sizes::ICON_XS).color(c.text_muted).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 });
        let mut head = row().w_full().h(40.0).gap(8.0).items_center().cursor(Cursor::Pointer).child(chevron);
        head = head.child(text(minor.to_owned()).font(NAME).color(c.text).a11y_hidden());
        let known = (minor == release).then_some(title);
        head = head.children(known.map(|title| text(title).font(sizes::BODY).color(c.text_muted).truncate().min_w(0.0).shrink().a11y_hidden()));
        let folded = minor.to_owned();
        let label = known.map_or_else(|| minor.to_owned(), |title| format!("{minor}, {title}"));
        let head = headless::Button::new(ring(head, theme).key(format!("news-version-{minor}"))).label(label).expanded(open);
        let head = head.on_press(move |app: &mut Snowkite, _: &mut Tx| {
            app.onboarding.news.folds.insert(folded.clone(), !open);
        });
        let mut version = col().key(format!("version-{minor}")).w_full();
        if at > 0 {
            version = version.child(el().w_full().h(1.0).fill(c.tint_2));
        }
        version = version.child(head.build());
        if open {
            version = version.children(notes.patches.iter().map(|patch| {
                let name = (notes.patches.len() > 1).then(|| text(patch.version.clone()).font(sizes::LABEL).color(c.text_muted).role("heading").py(4.0));
                let items = patch
                    .items
                    .iter()
                    .map(|item| row().role("listitem").w_full().gap(8.0).child(text("•").font(sizes::SMALL).color(c.text_faint).a11y_hidden()).child(line(item, theme)));
                col().w_full().pl(20.0).pb(12.0).children(name).child(col().role("list").w_full().pl(4.0).gap(6.0).children(items))
            }));
        }
        version
    });
    col().children(versions)
}

/// A line of the changelog: links are their words alone, what is between backquotes is in the font of code.
fn line(source: &str, theme: &Theme) -> El {
    let (words, codes) = inline(source);
    let line = text(words).font(sizes::SMALL).color(theme.colors.text_secondary).wrap().grow(1.0).min_w(0.0);
    codes.into_iter().fold(line, |line, code| line.span_family(code, sizes::FAMILIES.1))
}

fn inline(source: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let mut plain = String::new();
    let mut rest = source;
    while let Some(at) = rest.find('[') {
        let link = rest[at + 1..].split_once("](").and_then(|(words, after)| Some((words, after.split_once(')')?.1)));
        plain.push_str(&rest[..at]);
        match link.filter(|(words, _)| !words.is_empty() && !words.contains(']')) {
            Some((words, after)) => {
                plain.push_str(words);
                rest = after;
            }
            None => {
                plain.push('[');
                rest = &rest[at + 1..];
            }
        }
    }
    plain.push_str(rest);
    let (mut words, mut codes) = (String::new(), vec![]);
    for (at, part) in plain.split('`').enumerate() {
        if at % 2 == 1 {
            codes.push(words.len()..words.len() + part.len());
        }
        words.push_str(part);
    }
    (words, codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_changelog_keeps_the_words_of_its_links_and_marks_its_code() {
        let (words, codes) = inline("See [the `docs`](https://a.b/c) [x] now");
        assert_eq!(words, "See the docs [x] now");
        assert_eq!(codes.iter().map(|code| &words[code.clone()]).collect::<Vec<_>>(), ["docs"]);
    }

    #[test]
    fn the_last_release_has_its_news() {
        assert!(RELEASES.iter().all(|release| told(release).is_some()), "write the news of the release in news.rs");
    }
}
