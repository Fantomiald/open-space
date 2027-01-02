//! What is read and pressed on the Swarm page: the agents, their names and what they do, the count, the head, and the
//! panel with the session open.

use rune::{Align, Cursor, Cx, El, PointerEvent, Shadow, TextStyle, Transition, Tx, el, row, text};
use rune_kit::headless;
use snowkite_core::state::desk::{NewSessionDraft, SwarmPanel};
use snowkite_core::state::swarm::layout::{HUB, LABEL, NEW, Point, Spot, Words};
use snowkite_core::state::swarm::people::{Agent, Run, TO_COME, Tone};
use snowkite_core::words::t;

use super::{BUTTON, Camera, Spotted, chosen, close_panel, fill, lay_again, open, open_run, pinch, pull, title_key, wheel};
use crate::icons::marks::{MarkSize, agent_mark, snowkite};
use crate::kit::{Button, Tone as Look, digits, frames, icon_button};
use crate::screens::decoration::agent_light::agent_light;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_beside_drawn};
use crate::screens::new_session::NewSession;
use crate::screens::sessions;
use crate::screens::shared::place;
use crate::screens::tour;
use crate::screens::window::session::SessionWindow;
use crate::theme::{Colors, Theme, sizes};
use crate::{Panel, Place, Snowkite, icons};

/// Under this zoom, the names are written larger.
const FAR: f32 = 0.58;
/// The panel leaves the page this much at the least: narrower, the page is under it.
const LEAST: f32 = 320.0;
const COUNT: TextStyle = TextStyle::new(40.0, sizes::SEMIBOLD).lh(40.0).tracking(-1.0);

/// How much of the page the panel covers, when it is open and leaves enough to look at.
pub(super) fn covered(app: &Snowkite) -> Option<f32> {
    app.state.desk.ui().swarm_panel()?;
    let width = app.swarm.size[0];
    let panel = place::slide_width(width, place::PANEL);
    (width - panel >= LEAST).then_some(panel)
}

pub(super) fn is_far(camera: Camera) -> bool {
    camera.zoom < FAR
}

/// Who waits for the user, or stopped, has its name in that colour.
fn ink(tone: Tone, c: &Colors) -> rune::Color {
    match tone {
        Tone::Ask => c.permission,
        Tone::Ko => c.error,
        Tone::Rest => c.text_muted,
        _ => c.text,
    }
}

fn show_names(app: &mut Snowkite, tx: &mut Tx) {
    app.swarm.unnamed = !app.swarm.unnamed;
    lay_again(app, tx);
}

/// Sees everyone again; what is open stays so.
fn show_all(app: &mut Snowkite, tx: &mut Tx) {
    (app.swarm.own, app.swarm.centers) = (None, false);
    tx.request_poll();
}

fn starts(menu: MenuItems) -> MenuItems {
    let session = Item::new(t().focus.new_session).key("swarm-starts-session").icon(icons::plus()).on_select(new_session);
    let pipeline = Item::new(t().swarm.launch).key("swarm-starts-pipeline").icon(icons::pipeline());
    menu.item(session).item(pipeline.on_select(launch))
}

fn launch(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_teams(true, None));
}

/// What the ground offers: something new, then how the page is looked at.
fn ground_menu(app: &Snowkite) -> MenuItems {
    let (me, words) = (&app.swarm, &t().swarm);
    let mut menu = starts(MenuItems::new(words.title));
    if me.own.is_some() {
        menu = menu.item(Item::new(words.whole).key("swarm-sees-all").icon(icons::minimize()).apart(true).on_select(show_all));
    }
    let (name, icon) = if me.unnamed { (words.show_names, icons::preview()) } else { (words.hide_names, icons::unwatch()) };
    menu = menu.item(Item::new(name).key("swarm-names-too").icon(icon).apart(me.own.is_none()).on_select(show_names));
    let (name, icon) = if me.full { (t().mods.dashboards.leave_full_screen, icons::minimize()) } else { (t().mods.dashboards.full_screen, icons::maximize()) };
    menu.item(Item::new(name).key("swarm-full-too").icon(icon).on_select(|app: &mut Snowkite, tx: &mut Tx| fill(app, !app.swarm.full, tx)))
}

fn new_session(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft::default())));
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    app.swarm.still.set(cx.is_reduced_motion());
    app.swarm.system_full.set(cx.is_full_screen());
    let theme = &app.look.theme;
    let words = &t().swarm;
    let full = app.swarm.full;
    let inside = rune::col().w_full().h_full().min_h(0.0).children((!full).then(|| head(app))).child(map(app, cx));
    let page = frames::page(app, "swarm").key("swarm").role("region").label(words.title).child(inside);
    place::slide_beside(page, "swarm", place::PANEL, panel(app, cx), theme, cx)
}

fn head(app: &Snowkite) -> El {
    let (theme, words) = (&app.look.theme, &t().swarm);
    let unnamed = app.swarm.unnamed;
    let (name, icon) = if unnamed { (words.show_names, icons::preview()) } else { (words.hide_names, icons::unwatch()) };
    let names = icon_button("swarm-names", name, icon).pressed(unnamed).on_press(show_names);
    let whole = icon_button("swarm-full", t().mods.dashboards.full_screen, icons::maximize()).on_press(|app: &mut Snowkite, tx: &mut Tx| fill(app, true, tx));
    let new = Button::new("swarm-new", t().focus.new_session).icon(icons::plus()).tone(Look::Primary).on_press(new_session);
    let head = frames::page_head("swarm-head", theme).child(frames::page_title(words.title, theme)).children(tour::button(app)).child(el().grow(1.0).min_w(8.0));
    head.child(names.build(theme)).child(whole.build(theme)).child(el().pl(4.0).shrink_by(0.0).child(new.build(theme)))
}

/// The session open, or the launcher.
fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    match app.state.desk.ui().swarm_panel()? {
        SwarmPanel::Session => Some(SessionWindow::of(app, app.state.opened()?, cx)),
        SwarmPanel::New => {
            let head = place::panel_head("swarm-new", close_panel, [], &app.look.theme).fill(app.look.theme.sheet());
            Some(rune::col().w_full().h_full().min_h(0.0).child(head).child(el().w_full().grow(1.0).min_h(0.0).child(NewSession::view(app, cx))))
        }
    }
}

/// What the head of a session, or of a pipeline's room, ends with while it is open over the Swarm page: it goes on in its
/// own page, or closes.
pub fn panel_buttons(app: &Snowkite, id: &str) -> Option<[El; 2]> {
    app.state.desk.ui().swarm_panel()?;
    let theme = &app.look.theme;
    let whole = icon_button(format!("swarm-open-{id}"), t().swarm.open_session, icons::maximize());
    let whole = whole.on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.leave_swarm_for_session()));
    let close = icon_button(format!("swarm-close-{id}"), t().settings.close, icons::close()).on_press(close_panel);
    Some([whole.build(theme), close.build(theme)])
}

fn map(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let (theme, me) = (&app.look.theme, &app.swarm);
    let c = &theme.colors;
    let room = el().key("swarm-map").w_full().grow(1.0).min_h(0.0).clip_soft(0.0).role("group").label(t().swarm.label);
    let room = room.on_layout_tx(|app: &mut Snowkite, [_, _, width, height], tx| {
        if app.swarm.size != [width, height] {
            app.swarm.size = [width, height];
            tx.request_poll();
        }
    });
    let room = room.on_wheel(wheel).on_magnify(pinch).on_pointer_move_local(|app: &mut Snowkite, _: PointerEvent, tx: &mut Tx| {
        let hidden = tx.clock() - app.swarm.pointed > BUTTON;
        app.swarm.pointed = tx.clock();
        if !(app.swarm.full && hidden) {
            tx.live_only();
        }
    });
    let Some(camera) = me.camera else { return room };
    let (Some(pan), Some(zoom)) = (&me.pan, &me.zoom) else { return room };
    let canvases = super::paint::canvases(&me.stage, c, me.still.get()).map(|canvas| canvas.absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden());
    let ground = el().absolute(0.0, 0.0).w_full().h_full().cursor(if me.grabbed.is_some_and(|held| held.1) { Cursor::Grabbing } else { Cursor::Default }).on_drag(pull);
    let ground = context_menu("swarm-ground", ground, ground_menu);
    let mark = el().absolute(-22.0, -22.0).inert().a11y_hidden().child(snowkite(44.0).color(c.text));
    // everyone is drawn at the size of the plan, then looked at from the camera
    let mut world = el().key("swarm-world").absolute(0.0, 0.0).size(1.0, 1.0).origin(0.0, 0.0).live_offset(pan).live_scale(zoom).child(mark);
    let free = me.free(covered(app));
    let room = room.children(canvases).child(ground);
    if me.people.is_empty() {
        return if me.awaits { room.child(world.children(to_come(app))).child(nobody(camera, free, theme)).children(leaves(app, cx)) } else { room.child(world) };
    }
    let drawn = Map { app, theme, far: is_far(camera), free, chosen: chosen(app) };
    for run in &me.people.runs {
        world = world.children(drawn.title(run));
    }
    for agent in me.people.agents() {
        world = world.children(drawn.agent(agent));
    }
    for one in &me.gone {
        world = world.child(drawn.drawn(&one.agent, one.spot, &one.place, "swarm-gone").inert().a11y_hidden());
    }
    let closer = me.own.is_some() || app.state.desk.ui().swarm_panel().is_some();
    room.child(world.children(drawn.start())).child(drawn.count(closer)).children((!closer).then(|| drawn.resting()).flatten()).children(drawn.corner()).children(leaves(app, cx))
}

/// A place nobody has yet.
fn vacant(key: &str, label: &'static str, side: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let plus = icons::sized(icons::plus(), sizes::ICON_MD).color(c.text_muted).group_color(c.text);
    let body = el().key(key.to_owned()).size(side, side).center().radius(side * 0.235).border(1.0, c.tint_4).border_dash(4.0, 3.0).fill(c.floor).hover_group();
    body.cursor(Cursor::Pointer).focus_ring(2.0, 3.0, c.focus).help(label).child(plus)
}

/// With nobody there, a session is started over the mark, a pipeline at its sides.
fn to_come(app: &Snowkite) -> Vec<El> {
    let (me, theme) = (&app.swarm, &app.look.theme);
    let first = [(NEW, t().focus.new_session, new_session as fn(&mut Snowkite, &mut Tx)), (TO_COME[0], t().swarm.launch, launch), (TO_COME[1], t().swarm.launch, launch)];
    let place = |(id, label, act): (&str, &'static str, fn(&mut Snowkite, &mut Tx))| {
        let side = me.plan.spots.get(id)?.size;
        let button = headless::Button::new(vacant(&format!("swarm-first-{id}"), label, side, theme)).label(label).on_press(act).build();
        Some(placed(format!("swarm-first-{id}-at"), me.spotted.get(id)?).child(el().absolute(-side / 2.0, -side / 2.0).child(button)))
    };
    first.into_iter().filter_map(place).collect()
}

/// What is said under the mark.
fn nobody(camera: Camera, free: Point, theme: &Theme) -> El {
    let (c, words) = (&theme.colors, &t().swarm);
    let title = text(words.empty_title).font(sizes::HEADING).color(c.text).role("heading");
    let said = text(words.empty_text).font(sizes::BODY).color(c.text_muted).align(Align::Center).wrap().max_w(340.0);
    let all = rune::col().key("swarm-empty").gap(6.0).items_center().child(title).child(said);
    el().absolute(0.0, camera.to_screen([0.0, HUB], free)[1] + 28.0).w(free[0]).center().child(all)
}

/// What is drawn around a point that moves. One that comes or goes is only partly seen.
fn placed(key: String, one: &Spotted) -> El {
    let place = el().key(key).absolute(0.0, 0.0).size(1.0, 1.0).origin(0.0, 0.0).live_offset(&one.shown).transition(Transition::identity());
    if one.comes.is_some() { place.live_opacity(&one.seen).live_scale(&one.grown) } else { place }
}

/// How it ended, or that it waits for the user: at the corner of a mark of `side`, or after the name of a pipeline.
fn state_badge(tone: Tone, side: f32, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let drawn = |icon: El| icon.size(side * 0.66, side * 0.66).icon_stroke_scale(1.7).color(c.floor);
    let (ground, sign) = match tone {
        Tone::Ok => (c.reply, drawn(icons::check())),
        Tone::Ko => (c.error, drawn(icons::close())),
        Tone::Ask => (c.permission, text("!").font(TextStyle::new(side * 0.75, sizes::SEMIBOLD).lh(side)).color(c.floor)),
        Tone::Work | Tone::Rest => return None,
    };
    Some(el().size(side, side).center().radius(side / 2.0).fill(ground).child(sign).inert().a11y_hidden())
}

struct Map<'a> {
    app: &'a Snowkite,
    theme: &'a Theme,
    far: bool,
    free: Point,
    chosen: Option<String>,
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * 1.3)
}

impl Map<'_> {
    /// An agent: its mark, and its name.
    fn agent(&self, agent: &Agent) -> Option<El> {
        let me = &self.app.swarm;
        Some(self.drawn(agent, *me.plan.spots.get(&agent.id)?, me.spotted.get(&agent.id)?, "swarm"))
    }

    fn drawn(&self, agent: &Agent, Spot { size: side, words, .. }: Spot, place: &Spotted, page: &str) -> El {
        let me = &self.app.swarm;
        let c = &self.theme.colors;
        let hidden = me.unnamed && agent.id == agent.session.clone().unwrap_or_default();
        let name = if hidden { t().swarm.title } else { agent.name.as_str() };
        let small = agent.helper.is_some();
        let mark = if agent.script {
            agent_mark(icons::terminal(), c.text_secondary, MarkSize::Md, None)
        } else {
            agent_light(agent.kind, &agent.name, if small { MarkSize::Sm } else { MarkSize::Md }, None, self.theme)
        };
        let mark = mark.size(side, side).radius(side * 0.235).opacity(if agent.tone == Tone::Rest { 0.6 } else { 1.0 });
        let key = format!("{page}-{}", agent.id);
        let on = self.chosen.as_deref() == Some(&agent.id);
        let mut body = el().size(side, side).radius(side * 0.235).child(mark).focus_ring(2.0, 3.0, c.focus);
        if on {
            body = body.child(el().absolute(-5.0, -5.0).size(side + 10.0, side + 10.0).radius(side * 0.235 + 5.0).border(1.0, c.text.alpha(0.6)).inert().a11y_hidden());
        }
        let corner = side / 3.0;
        body = body.children(state_badge(agent.tone, corner, self.theme).map(|badge| {
            let cut = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: self.theme.page, inset: false };
            badge.key(format!("{page}-{}-state", agent.id)).box_shadow(cut).absolute(side - corner + 5.0, side - corner + 5.0)
        }));
        let leads = me.people.runs.iter().any(|run| run.stages.first().is_some_and(|stage| stage.iter().any(|lead| lead.id == agent.id)));
        let help = [if words == Words::Hidden && !hidden { name } else { "" }, if leads { t().swarm.talk } else { "" }, agent.says];
        let help: Vec<&str> = help.into_iter().filter(|said| !said.is_empty()).collect();
        if !help.is_empty() {
            body = body.help(help.join(": "));
        }
        let state = match agent.tone {
            Tone::Rest => t().swarm.at_rest,
            Tone::Work => t().session.states.work,
            Tone::Ok => t().swarm.done,
            _ => agent.says,
        };
        let pressed = agent.id.clone();
        let opens = agent.session.is_some();
        let body = if opens { body.cursor(Cursor::Pointer) } else { body };
        let body = match agent.session.clone() {
            Some(session) => context_menu(key, body, move |app| sessions::menu_elsewhere(app, &session)),
            None => body.key(key),
        };
        let button = headless::Button::new(body).label(name.to_owned()).description(state.to_owned()).pressed(on).disabled(!opens);
        let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &pressed, tx)).build();
        let whole = placed(format!("{page}-{}-at", agent.id), place).child(el().absolute(-side / 2.0, -side / 2.0).child(button));
        if words == Words::Hidden {
            return whole;
        }
        const WIDE: f32 = 150.0;
        let named = text(agent.name.clone()).font(style(if self.far { 14.5 } else { 12.0 }, sizes::MEDIUM)).color(ink(agent.tone, c)).truncate().align(Align::Center).max_w(WIDE);
        let line = rune::col().w(WIDE).h(LABEL - 5.0).items_center().child(named).inert().a11y_hidden();
        whole.child(match words {
            Words::Over => line.justify_end().absolute(-WIDE / 2.0, -side / 2.0 - LABEL),
            _ => line.absolute(-WIDE / 2.0, side / 2.0 + 5.0),
        })
    }

    /// The place among the sessions where something new is started.
    fn start(&self) -> Option<El> {
        let me = &self.app.swarm;
        let side = me.plan.spots.get(NEW)?.size;
        let body = vacant("swarm-plus", t().swarm.start, side, self.theme);
        let button = headless::Button::new(body).label(t().swarm.start).build();
        let button = menu_beside_drawn("swarm-plus-menu", "swarm-plus", button, me.plus.as_ref()?, |_| starts(MenuItems::new(t().swarm.start)));
        Some(placed("swarm-plus-at".to_owned(), me.spotted.get(NEW)?).child(el().absolute(-side / 2.0, -side / 2.0).child(button)))
    }

    /// The name of a pipeline, and a point for each of its agents. Pressed, it opens what they say together.
    fn title(&self, run: &Run) -> Option<El> {
        let me = &self.app.swarm;
        let place = me.plan.titles.get(&run.id)?;
        let c = &self.theme.colors;
        let wide = me.scene.pipelines.iter().find(|one| one.id == run.id)?.title + 10.0;
        let points = row().gap(3.8).items_center().shrink_by(0.0).children(run.agents().map(|agent| {
            let color = match agent.tone {
                Tone::Ok => c.reply,
                Tone::Work => c.working,
                Tone::Ask => c.permission,
                Tone::Ko => c.error,
                Tone::Rest => c.tint_4,
            };
            el().size(4.2, 4.2).radius(2.1).fill(color)
        }));
        let over = run.over().then(|| state_badge(Tone::Ok, 14.0, self.theme)).flatten();
        let points = over.map_or(points, |badge| badge.key(format!("swarm-run-{}-over", run.id)).shrink_by(0.0));
        let name = (!me.unnamed).then(|| text(run.name.clone()).font(style(13.0, sizes::SEMIBOLD)).color(if run.calm { c.text_secondary } else { c.text }).truncate().min_w(0.0));
        let talk = icons::sized(icons::message(), 13.0).color(c.text_muted).group_color(c.text);
        let mut line = row().h(22.0).w(wide).px(5.0).gap(7.0).items_center().radius(sizes::RADIUS_SM).focus_ring(2.0, 2.0, c.focus);
        if run.lead.is_some() {
            line = line.hover_group().hover_fill(c.tint_2).help(t().swarm.talk).child(talk);
        }
        line = if place.rightward { line } else { line.justify_end() }.children(name).child(points);
        let (id, opens) = (run.id.clone(), run.lead.is_some());
        let line = if opens { line.cursor(Cursor::Pointer) } else { line };
        let lead = run.lead.clone();
        let line = match lead {
            Some(lead) => context_menu(format!("swarm-run-{}", run.id), line, move |app| sessions::menu_elsewhere(app, &lead)),
            None => line.key(format!("swarm-run-{}", run.id)),
        };
        let label = if me.unnamed { t().teams.title.to_owned() } else { run.name.clone() };
        let button = headless::Button::new(line).label(label).disabled(!opens).on_press(move |app: &mut Snowkite, tx: &mut Tx| open_run(app, &id, tx));
        let left = if place.rightward { -5.0 } else { 5.0 - wide };
        Some(placed(format!("swarm-run-{}-at", run.id), me.spotted.get(&title_key(&run.id))?).child(el().absolute(left, -15.0).child(button.build())))
    }

    /// How many are at work, at the foot of it.
    fn count(&self, closer: bool) -> El {
        let (c, words, people) = (&self.theme.colors, &t().swarm, &self.app.swarm.people);
        let busy = people.count(Tone::Work);
        let said = format!("{busy} {}, {}", (words.at_work)(busy as f64), (words.held)(people.runs.len() as f64, people.sessions() as f64));
        let about = |said: String, color| text(said).font(sizes::BODY).color(color).nowrap();
        let lines = rune::col().child(about((words.at_work)(busy as f64), c.text)).child(about((words.held)(people.runs.len() as f64, people.sessions() as f64), c.text_muted));
        let count = row().key("swarm-count").role("status").label(said).gap(10.0).items_center();
        let count = count.child(digits(text(busy.to_string()).font(COUNT)).color(c.text).a11y_hidden()).child(lines.a11y_hidden());
        let shown = if closer { 0.0 } else { 1.0 };
        el().pin(Some(22.0), None, None, Some(18.0)).inert().opacity(shown).child(count)
    }

    /// Those left alone for long, small, at the foot of it: one that works again goes up among the others.
    fn resting(&self) -> Option<El> {
        const SIDE: f32 = 22.0;
        const GAP: f32 = 6.0;
        // the count at the left, as much at the right so that they are in the middle
        const AROUND: f32 = 250.0;
        let (app, c) = (self.app, &self.theme.colors);
        let resting = &app.swarm.people.resting;
        let fits = ((self.free[0] - 2.0 * AROUND) / (SIDE + GAP)).max(0.0) as usize;
        if resting.is_empty() || fits < 3 {
            return None;
        }
        let marks = resting.iter().take(fits).map(|agent| {
            let mark = agent_light(agent.kind, &agent.name, MarkSize::Sm, None, self.theme).size(SIDE, SIDE).radius(SIDE * 0.235).opacity(0.6);
            let name = if app.swarm.unnamed { t().swarm.title } else { agent.name.as_str() };
            let body = el().size(SIDE, SIDE).radius(SIDE * 0.235).child(mark).focus_ring(2.0, 2.0, c.focus).cursor(Cursor::Pointer).help(name.to_owned());
            let session = agent.session.clone().unwrap_or_default();
            let body = context_menu(format!("swarm-{}", agent.id), body, move |app| sessions::menu_elsewhere(app, &session));
            let id = agent.id.clone();
            headless::Button::new(body).label(name.to_owned()).description(t().swarm.at_rest).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, tx)).build()
        });
        let line = row().key("swarm-resting").gap(GAP).children(marks.collect::<Vec<_>>());
        let count = digits(text((t().swarm.resting)(resting.len() as f64)).font(sizes::SMALL)).color(c.text_muted).nowrap();
        let all = rune::col().gap(6.0).items_center().child(line).child(count);
        Some(el().absolute(AROUND, app.swarm.size[1] - 18.0 - 46.0).w(self.free[0] - 2.0 * AROUND).center().child(all))
    }

    /// In the corner: the way back to the whole of it, else who waits for the user; in full screen, where it comes from.
    fn corner(&self) -> Option<El> {
        let (app, c, words) = (self.app, &self.theme.colors, &t().swarm);
        let at = |inside: El| el().key("swarm-corner").pin(None, None, Some(app.swarm.size[0] - self.free[0] + 18.0), Some(18.0)).child(inside);
        if app.swarm.own.is_some() {
            let whole = Button::new("swarm-whole", words.whole).on_press(show_all);
            return Some(at(whole.build(self.theme)));
        }
        if app.state.desk.ui().swarm_panel().is_some() {
            return None;
        }
        if app.swarm.full {
            return Some(at(text("snowkite.dev").font(sizes::BODY).color(c.text_muted)).inert());
        }
        let asks = app.swarm.people.agents().find(|agent| agent.tone == Tone::Ask)?.id.clone();
        let said = (words.waiting)(app.swarm.people.count(Tone::Ask) as f64);
        let body = row()
            .key("swarm-asks")
            .px(8.0)
            .h(sizes::CONTROL)
            .items_center()
            .radius(sizes::RADIUS_SM)
            .hover_fill(c.permission_soft)
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, 2.0, c.focus);
        let body = body.child(digits(text(said.clone()).font(sizes::STRONG)).color(c.permission));
        Some(at(headless::Button::new(body).label(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &asks, tx)).build()))
    }
}

/// In full screen, the button that leaves it, while the pointer moves.
fn leaves(app: &Snowkite, cx: &Cx<Snowkite>) -> Option<El> {
    let me = &app.swarm;
    let seen = me.full && me.last.is_some_and(|last| last - me.pointed < BUTTON);
    let button = icon_button("swarm-leave-full", t().mods.dashboards.leave_full_screen, icons::minimize()).on_press(|app: &mut Snowkite, tx: &mut Tx| fill(app, false, tx));
    let top = 14.0 + cx.full_screen_top_inset();
    seen.then(|| el().pin(None, Some(top), Some(14.0), None).child(button.build(&app.look.theme)))
}
