//! At the top of the appearance: Snowkite in small, in the style, the picture and the font chosen.

use rune::{El, SurfaceFit, TextStyle, col, el, row, text};
use snowkite_core::rules::wallpapers::wallpaper_path;
use snowkite_core::words::t;

use super::{Page, wallpaper};
use crate::icons;
use crate::kit::{digits, dot};
use crate::screens::shared::media::picture;
use crate::theme::{Theme, sizes};

const HIGH: f32 = 228.0;
/// The room of the conversation, for the widths its lines may have.
const LIST: f32 = 176.0;

fn whole() -> El {
    el().absolute(0.0, 0.0).w_full().h_full()
}

fn rail(theme: &Theme) -> El {
    let c = &theme.colors;
    let icons = [icons::message(), icons::pipeline(), icons::automaton(), icons::dashboard()].into_iter().enumerate().map(|(at, icon)| {
        let tile = row().size(22.0, 22.0).center().radius(sizes::RADIUS_SM);
        let tile = if at == 0 { tile.fill(c.tint_2) } else { tile };
        tile.child(icons::sized(icon, sizes::ICON_XS).color(if at == 0 { c.text } else { c.text_muted }))
    });
    col().w(22.0).h_full().py(4.0).gap(4.0).children(icons)
}

fn list(theme: &Theme) -> El {
    let c = &theme.colors;
    let tones = [c.permission, c.working, c.reply];
    let names = t().settings.prefs.rows.window_style.preview.sessions;
    let rows = names.iter().zip(tones).enumerate().map(|(at, (name, tone))| {
        let line = row().w_full().h(30.0).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM);
        let line = if at == 0 { line.fill(c.tint_2) } else { line };
        let name = text((*name).to_owned()).font(sizes::SMALL).color(if at == 0 { c.text } else { c.text_secondary }).truncate().shrink().min_w(0.0);
        line.child(dot(tone)).child(name)
    });
    col().w(LIST).h_full().py(4.0).gap(2.0).children(rows)
}

fn thread(page: &Page) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let look = page.app.look.choice();
    let words = &t().settings.prefs.rows.window_style.preview;
    let font = look.thread_text();
    // the widths of a real window, in this one
    let most = match look.thread_width {
        width if width.is_infinite() => f32::INFINITY,
        width => (width * 0.46).round(),
    };
    let said = |words: &str, font: TextStyle| text(words.to_owned()).font(font).color(c.text).wrap();
    let when = |at: &str| digits(text(at.to_owned()).font(sizes::CAPTION)).color(c.text_faint).shrink_by(0.0);
    let stamped = page.now.timestamps == Some(true);
    let mine = if look.terminal_thread {
        row().w_full().gap(8.0).child(text("❯").font(font).color(c.accent)).child(said(words.mine, font).grow(1.0).min_w(0.0))
    } else {
        let bubble = col().max_w_frac(0.86).px(12.0).py(8.0).radius(sizes::RADIUS_LG).fill(c.bubble_mine).border(1.0, c.bubble_mine_edge).child(said(words.mine, font));
        row().w_full().gap(8.0).justify_end().items_center().children(stamped.then(|| when("14:05"))).child(bubble)
    };
    let answer = row().w_full().gap(8.0);
    let answer = if look.terminal_thread { answer.child(text("●").font(font).color(c.reply)) } else { answer };
    let answer = answer.child(said(words.answer, font).grow(1.0).min_w(0.0));
    let took = (page.now.turn_duration != Some(false)).then(|| text(words.took).font(sizes::CAPTION).color(c.text_faint));
    col().w_full().max_w(most).gap(10.0).child(mine).child(answer).children(took)
}

pub fn view(page: &Page) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let now = page.now;
    let on = wallpaper::chosen(now);
    let version = now.wallpaper_version.as_ref().map(|version| version.as_str()).unwrap_or_default();
    let behind = (!on.is_empty()).then(|| picture(page.app, &wallpaper_path(on, version, !theme.light, true), "", SurfaceFit::Fill)).flatten();
    let ground = if behind.is_some() { theme.page.alpha(theme.panes.opacity) } else { theme.page };

    let field = row().w_full().h(30.0).px(10.0).items_center().radius(sizes::RADIUS_MD).fill(theme.typed_in()).border(1.0, c.line);
    let send = row().size(18.0, 18.0).center().radius(sizes::RADIUS_XS + 1.0).fill(c.accent).child(icons::sized(icons::send_up(), 10.0).color(c.accent_text));
    let hint = text(t().composer.composer.placeholder_short).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let field = field.child(hint).child(send);
    let name = t().settings.prefs.rows.window_style.preview.sessions[0];
    let head = row().w_full().h(30.0).px(12.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2);
    let head = head.child(text(name).font(sizes::LABEL).color(c.text).truncate().shrink().min_w(0.0));
    let talk = col().w_full().grow(1.0).min_h(0.0).px(12.0).py(12.0).clip_rounded(0.0).items_center().child(thread(page));
    let frame = col().grow(1.0).min_w(0.0).h_full().radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(ground).border(1.0, c.border);
    let frame = frame.child(head).child(talk).child(row().w_full().px(8.0).pb(8.0).child(field));

    let window = row().w_full().h_full().padding(8.0).gap(8.0).child(rail(theme));
    let window = if page.width > super::look::NARROW { window.child(list(theme)) } else { window }.child(frame);

    let shown = el().w_full().h(HIGH).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.floor).border(1.0, c.line);
    let shown = shown.children(behind.map(|behind| whole().child(behind))).child(whole().child(window)).a11y_hidden().inert();
    col()
        .key("look-preview")
        .w_full()
        .pt(20.0)
        .role("img")
        .label(t().settings.prefs.rows.window_style.preview.label)
        .child(theme.raised.iter().fold(shown, |shown, shadow| shown.box_shadow(*shadow)))
}
