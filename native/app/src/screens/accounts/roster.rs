//! Accounts and agents in one list (`src/command/Roster.tsx`): rank, usage, who takes over, in the order they do.

use rune::{Cursor, Cx, DragPayload, El, PayloadDragOutcome, PayloadHover, Tx, col, el, row, text};
use snowkite_core::help::format::capitalized;
use snowkite_core::rules::providers::{Relay, agent_clis, is_worker_cli};
use snowkite_core::words::t;

use super::agents;
use super::claude::relay::{self, Order, Standing};
use super::claude::usage::{self, UsageRow};
use super::claude::{panel, read};
use crate::kit::{digits, switch};
use crate::screens::settings::main::look;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const LIST: &str = "roster";
/// Under these widths the windows are narrower, then under the name.
const SHORT: f32 = 704.0;
const STACKED: f32 = 528.0;
const MENU: f32 = 32.0;

/// What is carried, and where it would land.
#[derive(Default)]
pub struct Carry {
    relay: Option<Relay>,
    over: Option<(Relay, bool)>,
}

struct Carried(Relay);

/// The columns, as wide as the list leaves them.
#[derive(Clone, Copy)]
struct Columns {
    room: f32,
    /// nobody else could take over: no rank, no switch
    alone: bool,
    phone: bool,
}

impl Columns {
    fn stacked(self) -> bool {
        self.room <= STACKED
    }

    fn rank(self) -> f32 {
        match (self.stacked(), self.alone) {
            (true, _) => 16.0,
            (_, true) => 0.0,
            _ => 20.0,
        }
    }

    fn window(self) -> f32 {
        if self.room <= SHORT { 80.0 } else { 128.0 }
    }

    fn relay(self) -> f32 {
        if self.alone { 0.0 } else { 44.0 }
    }
}

/// What a row shows, whoever it is about.
pub struct Entry {
    /// the key of the row; that of its parts start with it
    pub key: String,
    pub name: String,
    pub badge: El,
    /// its name and what follows it
    pub title: El,
    pub meta: Vec<El>,
    pub used: UsageRow,
    /// in place of what it used
    pub note: Option<El>,
    pub menu: El,
    pub under: Option<El>,
}

/// Whether there is more than one to take over.
fn several(app: &Snowkite) -> bool {
    let agents = agent_clis(read::preferences(app).agents.as_deref().unwrap_or_default());
    app.state.accounts.accounts().len() > 1 || agents.iter().any(|cli| read::is_ready(app, cli))
}

/// Where it stands, for the menu of its row; none with nobody else to take over.
pub fn standing(app: &Snowkite, relay: &str) -> Option<Standing> {
    several(app).then(|| relay::order(app).standing(app, relay)).flatten()
}

/// The list, one row for each account and agent, in the order they take over.
pub fn list(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().common.accounts;
    let phone = cx.window_width() <= look::PHONE;
    let alone = !several(app);
    // before it is laid out once: what the settings have beside it
    let room = cx.layout_size(LIST).map_or_else(|| cx.window_width() - if phone { 2.0 * look::PHONE_SIDE } else { 346.0 }, |[width, _]| width);
    let columns = Columns { room, alone, phone };
    let title = t().settings.prefs.groups.get("accounts").unwrap_or_default();
    let order = relay::order(app);
    let mut rows = vec![];
    for relay in order.everyone(app) {
        let entry = if is_worker_cli(&relay) { agents::entry(app, &relay) } else { relay::account_of(app, &relay).map(|account| panel::entry(app, account, cx)) };
        if let Some(entry) = entry {
            rows.push(line(app, &order, &relay, entry, columns));
        }
    }
    let c = &theme.colors;
    let mut list = col().key(LIST).w_full().role("list").label(title);
    if !columns.stacked() {
        list = list.child(head(columns, theme)).child(el().w_full().h(1.0).fill(c.tint_4));
    }
    for (at, one) in rows.into_iter().enumerate() {
        list = list.children((at > 0).then(|| el().w_full().h(1.0).fill(c.tint_1))).child(one);
    }
    let note = (!alone).then(|| {
        let said = format!("{} {}", words.agents.relay_note, words.agents.relay_drag);
        text(said).font(sizes::SMALL.lh(18.0)).color(c.text_muted).wrap().w_full()
    });
    let body = col().w_full().gap(20.0).children(note).child(list);
    look::group(
        "accounts",
        Some(title),
        if phone {
            body.px(look::PHONE_SIDE)
        } else if alone {
            body
        } else {
            body.mt(-8.0)
        },
        true,
        theme,
        phone,
    )
}

fn head(columns: Columns, theme: &Theme) -> El {
    let words = &t().common.accounts;
    let said = |words: String, width: f32| col().w(width).shrink_by(0.0).child(text(words).font(sizes::SMALL).color(theme.colors.text_faint).truncate());
    let relay = said(if columns.alone { String::new() } else { words.agents.relay.to_owned() }, columns.relay()).items_end();
    row()
        .w_full()
        .pb(8.0)
        .gap(16.0)
        .items_center()
        .a11y_hidden()
        .child(el().w(columns.rank()))
        .child(el().grow(1.0))
        .child(said(words.five_hour.to_owned(), columns.window()))
        .child(said(capitalized(words.week), columns.window()))
        .child(relay)
        .child(el().w(MENU))
}

fn line(app: &Snowkite, order: &Order, relay: &str, entry: Entry, columns: Columns) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let Entry { key, name, badge, title, meta, used, note, menu, under } = entry;
    let standing = if columns.alone { None } else { order.standing(app, relay) };
    let movable = standing.as_ref().is_some_and(|standing| standing.movable);
    let on = columns.alone || standing.as_ref().is_some_and(|standing| standing.on);
    let faded = |part: El| if on { part } else { part.opacity(0.5) };

    let number = standing.as_ref().and_then(|standing| standing.rank).map(|rank| rank.to_string()).unwrap_or_default();
    let number = digits(text(number).key(format!("{key}-rank")).font(sizes::SMALL)).color(c.text_faint);
    let mut rank = el().w(columns.rank()).h(24.0).center().shrink_by(0.0).a11y_hidden();
    rank = if movable {
        let grip = icons::sized(icons::grip(), sizes::ICON_SM).color(c.text_muted).group_opacity(0.0, 1.0);
        rank.child(number.group_opacity(1.0, 0.0)).child(el().absolute(0.0, 0.0).w_full().h_full().center().child(grip))
    } else {
        rank.child(number)
    };
    let who = col().grow(1.0).min_w(0.0).gap(2.0).child(title.key(format!("{key}-title"))).children(meta);
    let who = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(12.0).items_center().child(faded(badge)).child(faded(who));
    let toggle = standing.map(|standing| {
        let turned = relay.to_owned();
        let toggle = switch(format!("relay-{relay}-use"), (t().common.accounts.agents.relay_use)(&name), standing.on);
        toggle.on_change(move |app: &mut Snowkite, on, tx| relay::turn(app, &turned, on, tx)).build(theme)
    });

    let menu = el().size(MENU, MENU).center().shrink_by(0.0).child(menu);
    let body = if columns.stacked() {
        let first = row().w_full().gap(12.0).items_center().child(rank).child(who).children(toggle).child(menu);
        let used = note.map(|note| row().w_full().child(note)).or_else(|| usage::windows(&used, None, theme));
        let used = used.map(|used| row().w_full().pl(28.0).child(used.key(format!("{key}-usage"))));
        col().w_full().py(12.0).gap(10.0).child(first).children(used).children(under)
    } else {
        let both = 2.0 * columns.window() + 16.0;
        let used = note.or_else(|| usage::windows(&used, Some(columns.window()), theme)).unwrap_or_else(el);
        let used = row().key(format!("{key}-usage")).w(both).shrink_by(0.0).child(used);
        let relay = row().w(columns.relay()).shrink_by(0.0).justify_end().children(toggle);
        let first = row().w_full().gap(16.0).items_center().child(rank).child(who).child(used).child(relay).child(menu);
        let indent = columns.rank() + 16.0 + 48.0;
        col().w_full().min_h(59.0).justify_center().py(8.0).child(first).children(under.map(|under| row().w_full().pl(indent).py(4.0).child(under)))
    };

    // a little outside what is written, under it
    let side = if columns.phone || columns.stacked() { 0.0 } else { -12.0 };
    let ground = el().pin(Some(side), Some(2.0), Some(side), Some(2.0)).radius(sizes::RADIUS_MD).group_fill(c.tint_1).inert();
    let line = el().key(key).w_full().role("listitem").label(name).hover_group().child(ground).child(body);
    if columns.alone || order.standing(app, relay).is_none() { line } else { carried(app, relay, movable, line) }
}

/// The row of one that may take over: what is carried is dropped on it, and it is carried when it can move.
fn carried(app: &Snowkite, relay: &str, movable: bool, line: El) -> El {
    let carry = &app.claude.carry;
    let mut line = if carry.relay.as_deref() == Some(relay) { line.opacity(0.4) } else { line };
    if let Some((_, after)) = carry.over.as_ref().filter(|(over, _)| over == relay && carry.relay.as_deref() != Some(relay)) {
        let mark = el().h(2.0).radius(2.0).fill(app.look.theme.colors.accent).inert();
        line = line.child(if *after { mark.pin(Some(0.0), None, Some(0.0), Some(-1.0)) } else { mark.pin(Some(0.0), Some(-1.0), Some(0.0), None) });
    }
    let (hovered, target) = (relay.to_owned(), relay.to_owned());
    line = line
        .accepts_payload(|_: &Snowkite, payload: &DragPayload| payload.is::<Carried>())
        .on_payload_hover(move |app: &mut Snowkite, hover: &PayloadHover, _: &mut Tx| {
            let first = relay::order(app).first == hovered;
            if let Some(at) = hover.point() {
                app.claude.carry.over = Some((hovered.clone(), first || at.y > at.h / 2.0));
            } else if app.claude.carry.over.as_ref().is_some_and(|(over, _)| *over == hovered) {
                app.claude.carry.over = None;
            }
        })
        .on_payload_drop(move |app: &mut Snowkite, payload: &DragPayload, at, tx: &mut Tx| {
            if let Some(Carried(relay)) = payload.downcast_ref::<Carried>().filter(|_| app.claude.carry.relay.is_some()) {
                relay::put(app, relay, &target, at.y > at.h / 2.0, tx);
            }
        });
    if !movable {
        return line;
    }
    let start = relay.to_owned();
    line.cursor(Cursor::Grab)
        .drag_payload(Carried(relay.to_owned()))
        .on_payload_drag_start(move |app: &mut Snowkite, _, _: &mut Tx| app.claude.carry.relay = Some(start.clone()))
        .on_payload_drag_end(|app: &mut Snowkite, _: PayloadDragOutcome, _: &mut Tx| app.claude.carry = Carry::default())
}

/// What was carried cannot move any more: the end of its drag is never heard.
pub fn poll(app: &mut Snowkite) -> bool {
    let gone = app.claude.carry.relay.as_ref().is_some_and(|relay| !standing(app, relay).is_some_and(|standing| standing.movable));
    if gone {
        app.claude.carry = Carry::default();
    }
    gone
}

impl Carry {
    #[cfg(test)]
    pub fn carries(&self) -> bool {
        self.relay.is_some()
    }
}

/// The name of a row and what follows it.
pub fn title(name: &str, tags: Vec<El>, theme: &Theme) -> El {
    let name = text(name.to_owned()).font(look::heavier(sizes::BODY, sizes::MEDIUM)).color(theme.colors.text).truncate().max_w_full();
    // what does not fit beside the name goes under it: on the page it pushes the name out
    row().w_full().flex_wrap().gaps(2.0, 8.0).items_center().child(name).children(tags.into_iter().map(|tag| tag.shrink_by(0.0)))
}

/// What is said under a name, on one line.
pub fn meta(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(sizes::SMALL.lh(17.0)).color(theme.colors.text_muted).truncate().w_full()
}
