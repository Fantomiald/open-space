//! The steps on what the user already has: the other apps, the theme, and the end, where a conversation goes on.

use std::path::Path;

use rune::{Cursor, El, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::Value;
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::Conversation;
use snowkite_core::words::t;

use super::apps::{self, AGENTS, Kind, OWN, Offer, Part};
use super::look;
use super::setup::{self, Draft, First};
use super::steps::{Draw, HINT, REM, font, inset, press, radio, said};
use crate::icons::{self, marks};
use crate::screens::new_session;
use crate::theme::style::{Style, built_in};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, kit};

const LINES: f32 = 38.0 * REM;
const TILES: f32 = 47.0 * REM;
const LOGO: f32 = 32.0;
const RESUMED: usize = 3;
/// The styles offered, those shown first in the settings; one tile gives way to the theme of another app.
const LOOKS: [&str; 8] = [look::CLASSIC, "light", "tokyonight", "catppuccin", "github", "rosepine", "gruvbox", "dawn"];

fn style_of(app: &Snowkite, draft: &Draft, name: &str) -> Option<Style> {
    if name != OWN {
        return built_in(name);
    }
    let theme = app.onboarding.setup.others.theme(&draft.left)?;
    Style::parse(&serde_json::to_value(&theme.colors).unwrap_or(Value::Null))
}

/// The theme of the steps, once one was picked; none for the night they start in.
pub fn theme(app: &Snowkite, draft: &Draft) -> Option<Theme> {
    (draft.look != look::CLASSIC).then(|| style_of(app, draft, &draft.look)).flatten().map(|style| look::dressed(&draft.look, &style))
}

/// A window in small, in the colours of a style.
fn picture(style: &Style) -> El {
    let c = Colors::of(style, &[]);
    let line = |width: f32, color| el().w_frac(width).h(3.0).radius(1.5).fill(color);
    let side = col().w(34.0).h_full().px(6.0).py(7.0).gap(5.0).radius(5.0).fill(c.nav);
    let side = side.child(line(1.0, c.accent)).children((0..3).map(|_| line(1.0, c.text_muted.alpha(0.6))));
    let send = row().w_full().h(14.0).px(3.0).items_center().justify_end().radius(4.0).border(1.0, c.border).child(el().size(14.0, 8.0).radius(3.0).fill(c.accent));
    let page = col().grow(1.0).min_w(0.0).h_full().px(6.0).py(7.0).gap(5.0).radius(5.0).fill(c.work);
    let page = page.child(line(0.58, c.text)).child(line(0.86, c.text_muted.alpha(0.6))).child(line(0.7, c.text_muted.alpha(0.6))).child(el().grow(1.0)).child(send);
    row().w_full().h(96.0).padding(7.0).gap(5.0).radius(9.0).fill(c.floor).border(1.0, c.border).child(side).child(page).a11y_hidden()
}

impl Draw<'_> {
    fn logo(&self, mark: El) -> El {
        let c = &self.theme.colors;
        el().size(LOGO, LOGO).shrink_by(0.0).center().radius(8.0).fill(c.tint_1).border(1.0, c.tint_2).child(mark).a11y_hidden()
    }

    fn names(&self, title: &str, hint: &str) -> El {
        let c = &self.theme.colors;
        let title = text(title.to_owned()).font(font(13.5, sizes::SEMIBOLD)).color(c.text).truncate().w_full();
        col().grow(1.0).min_w(0.0).child(title).child(said(hint, HINT, c.text_muted).truncate().w_full().pt(2.0))
    }

    /// The box of what is taken; `some`: only a part of it is.
    fn tick(&self, key: String, name: &str, on: bool, some: bool, keys: Vec<String>) -> El {
        let c = &self.theme.colors;
        let part = some && !on;
        let mark = part.then(|| el().size(16.0, 16.0).center().radius(sizes::RADIUS_XS).fill(c.accent).child(el().size(8.0, 1.5).radius(1.0).fill(c.accent_text)));
        let tile = mark.unwrap_or_else(|| kit::tick(on, false, self.theme)).shrink_by(0.0).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, look::RING.color());
        let pressed = move |app: &mut Snowkite, tx: &mut Tx| apps::flip(app, &keys, !on, tx);
        headless::Button::new(tile.key(key)).label(name.to_owned()).on_press(pressed).build().role("checkbox").checked(on)
    }

    // The other apps

    pub(super) fn apps(&self) -> El {
        let words = &t().onboarding.apps;
        let head = self.head(Some(self.icon_orb(icons::download())), 20.0, words.title.to_owned(), words.lead.to_owned());
        let lines = self.app.onboarding.setup.others.offers().into_iter().map(|offer| self.offer(&offer));
        col().w_full().items_center().child(head).child(self.card(LINES).padding(6.0).gap(2.0).children(lines))
    }

    fn offer(&self, offer: &Offer) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.apps;
        let taken = |part: &&Part| !self.draft.left.contains(&offer.key(part.kind));
        let on: Vec<&str> = offer.parts.iter().filter(taken).map(|part| part.said.as_str()).collect();
        let hint = if on.is_empty() { words.nothing.to_owned() } else { on.join(", ") };
        let all = on.len() == offer.parts.len();
        let tick = self.tick(format!("setup-app-{}", offer.id), &offer.name, all, !on.is_empty(), offer.keys());
        let mark = if offer.id == AGENTS { icons::sized(icons::terminal(), 17.0) } else { marks::app_logo(&offer.id, 18.0) };
        let about = row().grow(1.0).min_w(0.0).gap(14.0).items_center().opacity(if on.is_empty() { 0.55 } else { 1.0 });
        let about = about.child(self.logo(mark.color(c.text))).child(self.names(&offer.name, &hint));
        let open = self.app.onboarding.setup.parts.as_deref() == Some(offer.id.as_str());
        let more = (offer.parts.len() > 1).then(|| {
            let arrow = icons::sized(if open { icons::chevron_up() } else { icons::chevron_down() }, 13.0).color(c.text_muted);
            let body = row().h(28.0).pl(10.0).pr(8.0).gap(6.0).items_center().shrink_by(0.0).radius(8.0).hover_fill(c.tint_2).hover_group();
            let body = body.child(said(words.choose, HINT, c.text_muted).group_color(c.text).a11y_hidden()).child(arrow);
            let id = offer.id.clone();
            let pressed = move |app: &mut Snowkite, _: &mut Tx| app.onboarding.setup.parts = (!open).then(|| id.clone());
            press(format!("setup-parts-{}", offer.id), &format!("{}, {}", words.choose, offer.name), body, pressed).expanded(open)
        });
        let line = row().w_full().px(12.0).py(11.0).gap(14.0).items_center().radius(10.0).hover_fill(c.tint_1).child(tick).child(about).children(more);
        let parts = open.then(|| col().w_full().pb(8.0).children(offer.parts.iter().map(|part| self.part(offer, part))));
        col().key(format!("setup-offer-{}", offer.id)).w_full().child(line).children(parts)
    }

    fn part(&self, offer: &Offer, part: &Part) -> El {
        let c = &self.theme.colors;
        let words = &t().onboarding.apps.parts;
        let name = match part.kind {
            Kind::Theme => words.theme,
            Kind::Projects => words.projects,
            Kind::Servers => words.servers,
            Kind::Conversations => words.conversations,
        };
        let key = offer.key(part.kind);
        let on = !self.draft.left.contains(&key);
        let tick = self.tick(format!("setup-part-{key}"), &format!("{name}, {}", offer.name), on, on, vec![key]);
        let detail = said(part.detail.clone(), HINT, c.text_muted).truncate().min_w(0.0).shrink();
        let line = row().w_full().pl(58.0).pr(14.0).py(7.0).gap(14.0).items_center().hover_fill(c.tint_1).radius(8.0);
        line.child(tick).child(said(name, 13.0, c.text).grow(1.0).shrink_by(0.0)).child(detail)
    }

    // The theme

    pub(super) fn looks(&self) -> El {
        let words = &t().onboarding.look;
        let own = self.app.onboarding.setup.others.theme(&self.draft.left).filter(|_| self.draft.taken);
        let lead = own.filter(|_| self.draft.look == OWN).map_or_else(|| words.lead.to_owned(), |theme| (words.from)(&theme.app_name));
        let head = self.head(Some(self.icon_orb(icons::palette())), 20.0, words.title.to_owned(), lead);
        let from = own.map(|theme| (OWN, theme.name.clone()));
        let name_of = |id: &'static str| t().settings.prefs.rows.window_style.options.get(id).unwrap_or(id).to_owned();
        let taken = from.as_ref().map(|(_, name)| name.clone());
        let shipped = LOOKS.iter().map(|id| (*id, name_of(id))).filter(|(_, name)| Some(name) != taken.as_ref());
        let tiles: Vec<El> = from.into_iter().chain(shipped).take(LOOKS.len()).filter_map(|(id, name)| self.look_tile(id, &name)).collect();
        let columns = if self.room.narrow { 2 } else { 4 };
        let mut lines = col().w_full().max_w(TILES).gap(12.0).role("radiogroup").label(words.title);
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            let line = (0..columns).map(|_| col().grow(1.0).flex_basis(0.0).min_w(0.0).children(tiles.next())).collect::<Vec<_>>();
            lines = lines.child(row().w_full().gap(12.0).children(line));
        }
        col().w_full().items_center().child(head).child(lines)
    }

    fn look_tile(&self, id: &'static str, name: &str) -> Option<El> {
        let c = &self.theme.colors;
        let style = style_of(self.app, self.draft, id)?;
        let on = self.draft.look == id;
        let title = text(name.to_owned()).font(font(13.0, sizes::MEDIUM)).color(c.text).truncate().min_w(0.0).shrink();
        let foot = row().w_full().h(38.0).px(6.0).items_center().child(title);
        let body = col().w_full().pt(6.0).px(6.0).radius(14.0).fill(c.nav).hover_fill(c.canvas).box_shadow(if on { inset(1.5, c.accent) } else { inset(1.0, c.tint_2) });
        let body = body.child(picture(&style)).child(foot.a11y_hidden());
        let choose = move |app: &mut Snowkite, tx: &mut Tx| setup::edit(app, tx, |draft| id.clone_into(&mut draft.look));
        Some(radio(format!("setup-look-{id}"), name, on, body, choose))
    }

    // The end

    /// The latest conversations that can go on: their agent is ready, their folder one the agents may work in. None once left.
    fn recent(&self) -> Vec<&Conversation> {
        if self.draft.left.contains(&format!("{AGENTS}.{}", Kind::Conversations.key())) {
            return vec![];
        }
        let ready = |one: &&Conversation| self.facts.ready.iter().any(|cli| cli == one.provider.as_deref().unwrap_or("claude"));
        let allowed = |one: &&Conversation| one.cwd.as_deref().is_some_and(|cwd| self.facts.roots.iter().any(|root| Path::new(cwd).starts_with(root)));
        self.app.onboarding.setup.others.recent.iter().filter(ready).filter(allowed).take(RESUMED).collect()
    }

    pub(super) fn start_words(&self) -> (String, String) {
        let words = &t().onboarding.launch;
        if self.recent().is_empty() {
            let agent = setup::name_of(self.app, self.facts.agent());
            (words.first.to_owned(), (words.first_lead)(&home_relative(&self.facts.home), &agent))
        } else {
            (words.resume.to_owned(), words.resume_lead.to_owned())
        }
    }

    pub(super) fn start(&self) -> El {
        let words = &t().onboarding.launch;
        let (title, lead) = self.start_words();
        let head = self.head(Some(self.icon_orb(icons::check())), 20.0, title, lead);
        let mut lines: Vec<El> = self.recent().into_iter().map(|conversation| self.conversation(conversation)).collect();
        if lines.is_empty() {
            lines.push(self.first("setup-tour".to_owned(), icons::sized(icons::sessions(), 17.0), words.tour, words.tour_hint, First::Tour));
        }
        col().w_full().items_center().child(head).child(self.card(LINES).padding(6.0).children(lines))
    }

    fn conversation(&self, conversation: &Conversation) -> El {
        let c = &self.theme.colors;
        let agent = conversation.provider.as_deref().unwrap_or("claude");
        let ink = if agent == "codex" { c.codex } else { c.account_orange };
        let folder = conversation.cwd.as_deref().map(home_relative).unwrap_or_default();
        let hint = format!("{folder} · {}", new_session::said_age(conversation.updated_at));
        self.first(
            format!("setup-resume-{}", conversation.id),
            marks::agent_logo(agent, 17.0).color(ink),
            &conversation.title,
            &hint,
            First::Resume(Box::new(conversation.clone())),
        )
    }

    /// What starts at a press, once the settings are in.
    fn first(&self, key: String, mark: El, title: &str, hint: &str, first: First) -> El {
        let c = &self.theme.colors;
        let arrow = icons::sized(icons::chevron_right(), 14.0).color(c.text_faint).shrink_by(0.0);
        let body = row().w_full().px(12.0).py(11.0).gap(14.0).items_center().radius(10.0).hover_fill(c.tint_1);
        let body = body.child(self.logo(mark)).child(self.names(title, hint).a11y_hidden()).child(arrow);
        press(key, title, body, move |app: &mut Snowkite, tx: &mut Tx| setup::finish(app, Some(first.clone()), tx)).description(hint.to_owned())
    }
}
