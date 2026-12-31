//! The colours of a style, worked out from the few it gives as `themeColors` and `themeVariables` do
//! (`src/design/themes.ts`), with what `src/design/tokens.css` says once for all styles.

use rune::Color;

use super::style::{Rgb, Style};
use super::wallpaper::Panes;

/// Declares the colours, each with the tokens of the page it stands for.
macro_rules! colors {
    ($($(#[$note:meta])* $field:ident: $($token:literal)+),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Colors {
            $($(#[$note])* pub $field: Color),*
        }

        impl Colors {
            /// Every colour by the names the page gives it: some colours have several.
            pub fn named(&self) -> Vec<(&'static str, Color)> {
                vec![$($(($token, self.$field)),+),*]
            }
        }
    };
}

colors! {
    /// behind everything
    floor: "--theme-floor" "--color-bg" "--color-backdrop" "--float-floor",
    /// the rail, the list, the bars at the side of a page
    nav: "--theme-nav" "--glass-rgb" "--glass" "--panel" "--float-nav",
    /// what `nav` goes down to: `Theme::nav_fill`
    nav_low: "--theme-nav-low",
    /// the working cards: a session, a page, a dialog
    work: "--theme-work" "--color-surface" "--float-work" "--selected-text",
    /// what `work` goes down to: `Theme::work_fill`
    work_low: "--theme-work-low",
    /// the head of a card
    head: "--theme-head" "--float-head",
    /// the same, of the card in use when there are several
    head_active: "--float-head-active",
    /// a field, a menu, a popover, a notice
    field: "--theme-field" "--color-surface-raised" "--glass-dense-rgb" "--glass-strong" "--glass-solid" "--menu-solid" "--float-field",
    /// the panel on the right, code, a shell, a diff, a canvas
    canvas: "--theme-canvas" "--color-surface-sunken" "--float-canvas",
    /// a flat tile in a card
    node: "--theme-node" "--float-node",
    /// the tab shown, over the tray it is in
    tab_raised: "--tab-raised",
    /// the edge of a card
    border: "--theme-edge" "--color-border" "--glass-edge" "--float-edge" "--float-nav-edge",
    /// the edge of a menu or a field
    line: "--theme-line" "--color-border-strong" "--float-line",

    text: "--color-text" "--ink" "--selected",
    text_secondary: "--color-text-secondary",
    text_muted: "--color-text-muted",
    text_faint: "--color-text-faint",
    accent: "--color-accent",
    /// written on the accent
    accent_text: "--color-accent-text",
    accent_soft: "--color-accent-soft",
    focus: "--color-focus",

    /// a light hover
    tint_1: "--tint-1",
    /// chosen, a hairline
    tint_2: "--tint-2",
    /// the hover of a button, the edge of a menu
    tint_3: "--tint-3",
    /// emphasis
    tint_4: "--tint-4",
    glass_tint: "--glass-tint",
    /// a slider's
    track: "--track",
    shade_1: "--shade-1",
    shade_2: "--shade-2",
    shade_3: "--shade-3",
    knob: "--knob",
    knob_off: "--knob-off",
    /// behind a dialog
    overlay: "--color-overlay",
    /// behind a picture opened in large
    overlay_strong: "--color-overlay-strong",
    /// the user's own messages
    bubble_mine: "--bubble-mine",
    bubble_mine_edge: "--bubble-mine-edge",
    /// the words a search found
    mark: "--mark",
    mark_text: "--mark-text",
    /// a row lit for a moment
    flash: "--flash",
    /// the arrow of a select
    chevron: "--select-chevron",

    panel_active: "--panel-active",
    panel_input: "--panel-input",
    panel_raised: "--panel-raised",
    panel_line: "--panel-line",
    panel_bubble: "--panel-bubble",
    panel_selected: "--panel-selected",
    panel_divider: "--panel-divider",
    panel_edge: "--panel-edge",
    panel_sunken: "--panel-sunken",

    /// it waits for the user
    permission: "--tone-permission" "--chart-4",
    permission_soft: "--tone-permission-soft",
    /// it is done, to be read
    reply: "--tone-reply" "--pr-open" "--diff-add" "--chart-5",
    reply_soft: "--tone-reply-soft" "--diff-add-soft",
    /// it is at work
    working: "--tone-work" "--chart-2",
    working_soft: "--tone-work-soft" "--diff-hunk-soft",
    error: "--tone-error" "--pr-closed" "--diff-remove" "--chart-7",
    error_soft: "--tone-error-soft" "--diff-remove-soft",
    idle: "--tone-idle" "--pr-draft" "--chart-1",
    idle_soft: "--tone-idle-soft",
    /// said by another session
    peer: "--tone-peer" "--chart-3",
    peer_soft: "--tone-peer-soft",
    /// a conversation being compacted
    compact: "--tone-compact" "--pr-merged" "--chart-8",
    compact_soft: "--tone-compact-soft",
    /// the one colour of the context chart no tone has
    chart_6: "--chart-6",

    telegram: "--brand-telegram",
    slack: "--brand-slack",
    discord: "--brand-discord",
    codex: "--provider-codex",
    gemini: "--provider-gemini",
    kimi: "--provider-kimi",
    opencode: "--provider-opencode",
    /// an agent the user added
    custom_agent: "--provider-custom",
    account_orange: "--account-orange",
    account_green: "--account-green",
    account_violet: "--account-violet",
    account_pink: "--account-pink",
    account_teal: "--account-teal",
    account_sand: "--account-sand",

    /// the usage charts, a model each: `Theme::series`, where a style may have its own
    series_0: "--series-0",
    series_1: "--series-1",
    series_2: "--series-2",
    series_3: "--series-3",
    series_others: "--series-others",
    series_neutral: "--series-neutral",
    heat_0: "--heat-0",
    heat_1: "--heat-1",
    heat_2: "--heat-2",
    heat_3: "--heat-3",
    heat_4: "--heat-4",
    chart_grid: "--chart-grid",
    /// a QR code is dark on light in every style
    qr_dark: "--qr-dark",
    qr_light: "--qr-light",
}

/// How much what is written must stand out from what it is written on.
const TEXT: f64 = 4.5;
const SECONDARY: f64 = 5.5;
const MUTED: f64 = 4.5;
const FAINT: f64 = 4.5;
const TONE: f64 = 4.5;
/// How much of the text's colour is over what is pointed at or chosen (`tint_3`), and of its own under a badge.
const TINT: f64 = 0.11;
const BADGE: f64 = 0.16;

/// `color`, taken towards `toward` until it stands out from what is under it: `grounds`, which may depend on it.
fn readable(color: Rgb, grounds: impl Fn(Rgb) -> Vec<Rgb>, ratio: f64, toward: Rgb) -> Rgb {
    (0..=50).map(|step| color.mix(toward, f64::from(step) / 50.0)).find(|tried| grounds(*tried).iter().all(|ground| tried.contrast(*ground) >= ratio)).unwrap_or(toward)
}

/// The grounds with some of `color` over them.
fn tinted(grounds: &[Rgb], color: Rgb, share: f64) -> Vec<Rgb> {
    grounds.iter().map(|ground| ground.mix(color, share)).collect()
}

fn paint(color: Rgb) -> Color {
    Color::srgb(color.packed())
}

impl Colors {
    /// For what steps back whole: every word muted, whatever it says. The grounds and the lines stay.
    pub fn quiet(mut self) -> Self {
        let muted = self.text_muted;
        for ink in [
            &mut self.text,
            &mut self.text_secondary,
            &mut self.text_faint,
            &mut self.accent,
            &mut self.mark_text,
            &mut self.permission,
            &mut self.reply,
            &mut self.working,
            &mut self.error,
            &mut self.idle,
            &mut self.peer,
            &mut self.compact,
        ] {
            *ink = muted;
        }
        self
    }

    /// On panels that let `panes` of what is behind them through, dialogs and menus aside: those stay opaque.
    pub(super) fn on(mut self, panes: Panes) -> Self {
        if panes.see_through() {
            self.canvas = self.canvas.alpha(panes.opacity);
            self.head = self.tint_1.alpha(self.tint_1.a * panes.opacity);
            self.head_active = self.head;
            // still its own colour: marks are worked out from it
            self.node = self.node.alpha(0.4);
            self.border = self.border.alpha((panes.opacity * 2.0).min(1.0));
        }
        self
    }

    /// `behind`: what else is written on, a picture behind the panels.
    pub(super) fn of(style: &Style, behind: &[Rgb]) -> Self {
        let light = style.is_light();
        // the value of a light style, else of a dark one
        let either = |in_light: f64, in_dark: f64| if light { in_light } else { in_dark };
        let more = |key: &str| style.more.get(key).copied();

        let work = more("work").unwrap_or(style.surface);
        let floor = more("floor").unwrap_or(style.bg);
        let nav = more("nav").unwrap_or_else(|| floor.mix(work, either(0.6, 0.5)));
        let head = more("head").unwrap_or_else(|| work.mix(style.text, either(0.018, 0.025)));
        let field = more("field").unwrap_or_else(|| if light { work } else { work.mix(style.text, 0.065) });
        let canvas = more("canvas").unwrap_or_else(|| work.mix(floor, either(0.4, 0.5)));
        let node = more("node").unwrap_or_else(|| if light { work.mix(floor, 0.3) } else { work.mix(style.text, 0.045) });

        let surfaces = [&[floor, nav, work, head, field, canvas, node], behind].concat();
        let everywhere = |_| surfaces.to_vec();
        let text = readable(style.text, |tried| [everywhere(tried), tinted(&surfaces, tried, TINT)].concat(), TEXT, if light { Rgb::BLACK } else { Rgb::WHITE });
        let secondary = readable(more("secondary").unwrap_or_else(|| text.mix(style.muted, 0.45)), everywhere, SECONDARY, text);
        let muted = readable(style.muted, |tried| [everywhere(tried), tinted(&surfaces, text, TINT)].concat(), MUTED, text);
        let faint = readable(muted.mix(work, 0.35), everywhere, FAINT, text);
        let dark = floor.mix(Rgb::BLACK, 0.5);
        let accent_text = more("accentText").unwrap_or(if style.accent.contrast(Rgb::WHITE) >= style.accent.contrast(dark) { Rgb::WHITE } else { dark });

        let soft = |tone: Rgb| work.mix(tone, either(0.1, 0.16));
        let tone = |key: &str, in_light: u32, in_dark: u32| {
            let wanted = more(key).unwrap_or(Rgb::hex(if light { in_light } else { in_dark }));
            let grounds =
                |tried| [vec![floor, work, nav, field, soft(tried)], behind.to_vec(), tinted(&[&[floor, work, nav, field, node], behind].concat(), tried, BADGE)].concat();
            readable(wanted, grounds, TONE, text)
        };
        let permission = tone("permission", 0xb45309, 0xffb866);
        let reply = tone("reply", 0x15803d, 0x6fdc9b);
        let working = tone("working", 0x2563eb, 0x8cc2ff);
        let error = tone("error", 0xdc2626, 0xff8f8a);
        let idle = tone("idle", 0x71717a, 0xa0a5b3);
        let peer = tone("peer", 0xbe185d, 0xf29bd2);
        let compact = tone("compact", 0x7c3aed, 0xc9a6ff);
        let plain_grounds = [&[floor, work, nav, field, node], behind].concat();
        let hue = |in_light: u32, in_dark: u32| paint(readable(Rgb::hex(if light { in_light } else { in_dark }), |_| plain_grounds.clone(), TONE, text));
        // an agent's name is written in a badge too
        let agent = |in_light: u32, in_dark: u32| {
            let grounds = |tried| [plain_grounds.clone(), tinted(&[&[floor, work, nav, node], behind].concat(), tried, BADGE)].concat();
            paint(readable(Rgb::hex(if light { in_light } else { in_dark }), grounds, TONE, text))
        };

        let ink = |in_light: f32, in_dark: f32| paint(text).alpha(if light { in_light } else { in_dark });
        let shade = |in_light: f32, in_dark: f32| if light { Color::srgb(0x18181b).alpha(in_light) } else { Color::BLACK.alpha(in_dark) };
        let panel = |share: f64| paint(nav.mix(text, share));
        let plain = |in_dark: u32| if light { Color::WHITE } else { Color::srgb(in_dark) };
        let heat = Color::srgb(0x4f8ff7);

        Self {
            floor: paint(floor),
            nav: paint(nav),
            nav_low: paint(if light { nav } else { nav.mix(floor, 0.3) }),
            work: paint(work),
            work_low: paint(if light { work } else { work.mix(floor, 0.3) }),
            head: paint(head),
            head_active: paint(head.mix(text, 0.03)),
            field: paint(field),
            canvas: paint(canvas),
            node: paint(node),
            tab_raised: paint(if light { work } else { work.mix(text, 0.11) }),
            border: paint(style.border),
            line: paint(style.border.mix(text, either(0.06, 0.1))),

            text: paint(text),
            text_secondary: paint(secondary),
            text_muted: paint(muted),
            text_faint: paint(faint),
            accent: paint(style.accent),
            accent_text: paint(accent_text),
            accent_soft: paint(style.accent).alpha(if light { 0.1 } else { 0.16 }),
            focus: paint(more("focus").unwrap_or(style.accent)),

            tint_1: ink(0.035, 0.04),
            tint_2: ink(0.07, 0.07),
            tint_3: ink(0.11, 0.11),
            tint_4: ink(0.18, 0.2),
            glass_tint: ink(0.05, 0.05),
            track: ink(0.16, 0.22),
            shade_1: shade(0.05, 0.18),
            shade_2: shade(0.08, 0.3),
            shade_3: shade(0.12, 0.5),
            knob: plain(0xececee),
            knob_off: plain(0xc9cace),
            overlay: if light { Color::srgb(0x18181b).alpha(0.2) } else { Color::srgb(0x08090c).alpha(0.55) },
            overlay_strong: Color::srgb(0x04060a).alpha(0.88),
            bubble_mine: ink(0.04, 0.07),
            bubble_mine_edge: ink(0.06, 0.06),
            mark: paint(permission).alpha(if light { 0.18 } else { 0.24 }),
            mark_text: paint(permission),
            flash: ink(0.06, 0.08),
            chevron: Color::srgb(0x9aa0b4),

            panel_active: panel(0.02),
            panel_input: panel(0.03),
            panel_raised: panel(0.035),
            panel_line: panel(0.04),
            panel_bubble: panel(0.05),
            panel_selected: panel(0.08),
            panel_divider: panel(0.09),
            panel_edge: panel(0.14),
            panel_sunken: paint(nav.mix(floor, 0.5)),

            permission: paint(permission),
            permission_soft: paint(soft(permission)),
            reply: paint(reply),
            reply_soft: paint(soft(reply)),
            working: paint(working),
            working_soft: paint(soft(working)),
            error: paint(error),
            error_soft: paint(soft(error)),
            idle: paint(idle),
            idle_soft: paint(soft(idle)),
            peer: paint(peer),
            peer_soft: paint(soft(peer)),
            compact: paint(compact),
            compact_soft: paint(soft(compact)),
            chart_6: paint(working.mix(compact, 0.5)),

            telegram: Color::srgb(0x26a5e4),
            slack: Color::srgb(0x4a154b),
            discord: Color::srgb(0x5865f2),
            codex: agent(0x52525b, 0xd6d9e0),
            gemini: agent(0x4f46e5, 0x8e9cff),
            kimi: agent(0x0e7490, 0x5cc8e6),
            opencode: agent(0x4d7c0f, 0xc4e06a),
            custom_agent: agent(0x78716c, 0xc8b8a2),
            account_orange: hue(0xb4532f, 0xd97757),
            account_green: hue(0x15803d, 0x6fdc9b),
            account_violet: hue(0x7c3aed, 0xc9a6ff),
            account_pink: hue(0xbe185d, 0xf29bd2),
            account_teal: hue(0x0f766e, 0x4fd1c5),
            account_sand: hue(0x78716c, 0xc8b8a2),

            series_0: heat,
            series_1: Color::srgb(0xcf7428),
            series_2: Color::srgb(0xa06cf0),
            series_3: Color::srgb(0x22a06b),
            series_others: Color::srgb(0x7d8597),
            series_neutral: Color::srgb(0x8e9ab8),
            heat_0: ink(0.06, 0.06),
            heat_1: heat.alpha(0.28),
            heat_2: heat.alpha(0.5),
            heat_3: heat.alpha(0.75),
            heat_4: Color::srgb(0x6fa6ff),
            chart_grid: ink(0.07, 0.07),
            qr_dark: Color::srgb(0x111111),
            qr_light: Color::WHITE,
        }
    }
}
