//! One action of a session as Claude Code shows it: "Bash(the command)", then its first lines, how many lines a file
//! read had, the picture it read, or that it is still running or failed (`src/command/ActionBlock.tsx`).

use rune::{Color, Cursor, El, LoopSpec, Shadow, Span, SurfaceFit, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless;
use snowkite_core::net::files::attachment;
use snowkite_core::state::Kind;
use snowkite_core::state::thread::feed::{Call, action_name};
use snowkite_core::words::t;

use crate::Snowkite;
use crate::screens::changes::edit;
use crate::screens::shared::media::{Kind as Shape, Original, Source, Viewed, open, picture};
use crate::theme::{Colors, sizes};

/// The lines of an output shown before "… +N lines" opens the rest.
const SHOWN_LINES: usize = 3;
/// The room of a picture read.
const PICTURE: (f32, f32) = (384.0, 256.0);
/// Where the words start in a conversation read as a terminal, after the dot, and the room of the corner before an output.
const COLUMN: f32 = 28.0;
const CORNER: f32 = 24.0;

/// What a call gave back is quiet, and red when it failed.
pub(super) fn ink(ok: Option<bool>, c: &Colors) -> Color {
    if ok == Some(false) { c.error } else { c.text_muted }
}

/// How the lines of a block are written, as bubbles or as a terminal.
struct Look<'a> {
    c: &'a Colors,
    terminal: bool,
    ink: Color,
}

impl Look<'_> {
    /// Words under the action; in a terminal, `gap` after a corner that ties them to it ("⎿", drawn: the one of the fonts is too small).
    fn under(&self, words: El, gap: f32) -> El {
        if !self.terminal {
            return row().w_full().px(sizes::SPACE_3).child(words);
        }
        let corner = el().size(6.0, 12.0).border_sides([0.0, 0.0, 1.0, 1.0], self.ink);
        row().w_full().pl(COLUMN).pr(sizes::SPACE_3).items_start().child(row().w(gap).pl(5.0).pt(2.0).child(corner)).child(words)
    }

    fn summary(&self, words: impl Into<String>) -> El {
        self.under(text(words.into()).font(sizes::SMALL).color(self.ink).wrap().grow(1.0).min_w(0.0), 18.0)
    }

    /// Several lines as they were written: a long one is reached by scrolling sideways.
    fn output(&self, key: &str, lines: &[String]) -> El {
        let size = if self.terminal { sizes::TEXT_SM } else { sizes::TEXT_XS };
        let font = TextStyle::new(size, sizes::REGULAR).lh(size * 1.55).mono();
        let words = text(lines.join("\n")).key(format!("{key}-output")).font(font).color(self.ink).selectable(true);
        self.under(row().grow(1.0).min_w(0.0).scroll_x().child(words), CORNER)
    }

    /// "● Bash(npm test)": the dot is there in a terminal only.
    fn head(&self, key: &str, call: &Call) -> El {
        let c = self.c;
        let name = action_name(&call.tool);
        let strong = Span::new(0, name.len()).weight(sizes::SEMIBOLD);
        let words = rich(title(call), vec![strong]).font(sizes::CODE).color(c.text).selectable(true).wrap().wrap_anywhere().grow(1.0).min_w(0.0);
        let mut head = row().w_full().items_start().py(sizes::SPACE_2).pr(sizes::SPACE_3);
        if self.terminal {
            let tone = match call.ok {
                None => c.text_muted,
                Some(true) => c.reply,
                Some(false) => c.error,
            };
            let mut dot = el().key(format!("{key}-dot")).size(8.0, 8.0).radius(4.0).fill(tone);
            if call.ok.is_none() {
                dot = dot.looping(LoopSpec::opacity(1.2, 0.0, 0.3, 1.0));
            }
            head = head.child(row().w(COLUMN).h(sizes::CODE.line_height).pl(sizes::SPACE_2).items_center().child(dot));
        }
        head.child(words)
    }
}

/// "Bash(npm test)", or the name alone when nothing more is known.
fn title(call: &Call) -> String {
    let name = action_name(&call.tool);
    if call.detail.is_empty() { name } else { format!("{name}({})", call.detail) }
}

fn press(key: &str, open: bool, words: String, look: &Look, id: (String, u64)) -> El {
    let visual = row()
        .key(format!("{key}-more"))
        .w_fit()
        .h(14.0)
        .ml(if look.terminal { COLUMN + CORNER } else { sizes::SPACE_3 })
        .items_center()
        .radius(sizes::RADIUS_XS)
        .cursor(Cursor::Pointer)
        .hover_group()
        .focus_ring(2.0, 2.0, look.c.focus)
        .child(text(words.clone()).font(sizes::SMALL.mono()).color(look.c.text_muted).group_color(look.c.text).a11y_hidden());
    let press = move |app: &mut Snowkite, _: &mut Tx| {
        if !app.blocks.opened.remove(&id) {
            app.blocks.opened.insert(id.clone());
        }
    };
    headless::Button::new(visual).label(words).expanded(open).on_press(press).build()
}

/// The picture a call read, opened large by a press.
// ponytail: always the same room, the picture whole in its middle; as large as the picture once `media` tells its size
fn picture_read(app: &Snowkite, key: &str, id: &str, name: &str, call: &Call, look: &Look) -> El {
    let path = attachment(id, name);
    let alt = call.detail.rsplit('/').next().unwrap_or_default();
    let words = t().session.feed.image_title;
    let key = format!("{key}-picture");
    let viewed =
        Viewed { source: Source::Server(path.clone()), name: alt.to_owned(), kind: Shape::Picture, caption: call.detail.clone(), original: Original::Itself, back: key.clone() };
    let frame = row()
        .key(key)
        .w_full()
        .max_w(PICTURE.0)
        .h(PICTURE.1)
        .clip_rounded(sizes::RADIUS_SM)
        .border(1.0, look.c.tint_2)
        .focus_ring(2.0, 2.0, look.c.focus)
        .cursor(Cursor::ZoomIn)
        .help(words)
        .focusable(true)
        .role("button")
        .label(if alt.is_empty() { words.to_owned() } else { format!("{alt}, {words}") })
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, viewed.clone(), tx))
        .children(picture(app, &path, alt, SurfaceFit::Fit));
    row().w_full().pl(if look.terminal { COLUMN + CORNER } else { sizes::SPACE_3 }).pr(sizes::SPACE_3).child(frame)
}

/// What the call gave back, or how it stands while it has nothing to show.
fn outcome(app: &Snowkite, key: &str, id: &str, call: &Call, lines: &[String], look: &Look) -> Option<El> {
    let words = &t().session.feed.action;
    let output = call.output.as_ref();
    Some(match call.ok {
        None => look.summary(words.running),
        Some(_) if let Some(name) = output.and_then(|output| output.image.as_deref()).filter(|name| !name.is_empty()) => picture_read(app, key, id, name, call, look),
        Some(_) if let Some(read) = output.filter(|output| output.read) => look.summary((words.read)(read.total as f64)),
        Some(_) if !lines.is_empty() => look.output(key, lines),
        Some(true) if call.quiet => return None,
        Some(true) => look.summary(words.empty),
        Some(false) => look.summary(words.failed),
    })
}

pub(super) fn view(app: &Snowkite, id: &str, at: usize) -> Option<El> {
    let item = app.state.items(id).get(at)?;
    let Kind::Tool(call) = &item.kind else { return None };
    if let Some(diff) = &call.diff {
        return Some(edit(app, &format!("diff-{id}-{}", item.id), diff));
    }
    let c = &app.look.theme.colors;
    let look = Look { c, terminal: app.look.choice().terminal_thread, ink: ink(call.ok, c) };
    let key = format!("action-{id}-{}", item.id);
    let place = (id.to_owned(), item.id);
    let open = app.blocks.opened.contains(&place);
    let words = &t().session.feed;
    let output = call.output.as_ref().filter(|output| !output.read);
    let (kept, total) = output.map_or((&[][..], 0), |output| (&output.lines[..], output.total));
    let lines = if open { kept } else { &kept[..kept.len().min(SHOWN_LINES)] };
    let left = |shown: usize| total.saturating_sub(shown as u64) as f64;
    let cut = (open && left(kept.len()) > 0.0).then(|| look.summary((words.action.cut)(left(kept.len()))));
    let more = (total > SHOWN_LINES as u64).then(|| press(&key, open, if open { words.diff.less.to_owned() } else { (words.diff.more)(left(lines.len())) }, &look, place));
    let mut under = [outcome(app, &key, id, call, lines, &look), cut, more].into_iter().flatten().peekable();
    let head = look.head(&key, call);
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let mut block = col().key(key).w_full().min_w(0.0).radius(sizes::RADIUS_MD).fill(c.canvas).box_shadow(edge).role("article").label(title(call)).child(head);
    // the line under the action is there even when nothing follows it
    block = block.child(el().w_full().h(1.0).fill(c.tint_2));
    if under.peek().is_some() {
        block = block.child(col().w_full().min_w(0.0).py(sizes::SPACE_2).gap(2.0).children(under));
    }
    Some(block)
}
