//! The pictures of a conversation: those an agent draws, from the wait to their buttons, and those the user sent
//! (`src/command/Pictures.tsx`).

use std::rc::Rc;

use rune::{Cursor, Cx, El, ImageMenu, Pixels, SurfaceFit, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format;
use snowkite_core::net::files::{attachment, download as download_path};
use snowkite_core::protocol::{ClientMessage, GeneratedPicture, ImageFailure, ImageFailureCause, Preferences, SentFile};
use snowkite_core::rules::js;
use snowkite_core::rules::machines::machine_of;
use snowkite_core::rules::providers::sign_in_command;
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::layout::picture_ratio::{asked_ratio, picture_ratio};
use snowkite_core::state::store::scope;
use snowkite_core::state::thread::feed::{Subagent, SubagentStatus};
use snowkite_core::words::t;

use super::load::Shown;
use super::locale;
use super::viewer::{Kind, Original, Source, Viewed, open};
use crate::Snowkite;
use crate::desktop::files::save_as;
use crate::icons;
use crate::kit::{Button, Tone, digits};
use crate::screens::decoration::ground::picture_field;
use crate::theme::sizes;

/// How large one picture may be, then each of several.
const ALONE: (f32, f32) = (544.0, 384.0);
const AMONG: (f32, f32) = (352.0, 240.0);
const PROMPT_SHOWN: usize = 160;
/// Under this width, the buttons of a picture are their icons.
const NARROW: f32 = 368.0;

/// The picture at `path` (an address of `snowkite_core::net::files`), or None until it is here; that it cannot be shown is
/// said in its place. It takes the size its parent gives, and has the menu of a picture.
pub fn picture(app: &Snowkite, path: &str, name: &str, fit: SurfaceFit) -> Option<El> {
    match app.media.pictures.borrow_mut().get(app, path) {
        Shown::Waiting => None,
        Shown::Failed => Some(lost(app)),
        Shown::Here(image, bytes) => {
            let menu = ImageMenu::new(&image).save_bytes(bytes).file_name(name.to_owned());
            Some(el().role("img").label(name.to_owned()).w_full().h_full().pixels_fit(image.pixels(), fit).image_menu(menu))
        }
    }
}

/// The pixels of the picture at `path`, for who draws another from them: None until they are here, `Some(None)` when they
/// never will be.
pub fn pixels(app: &Snowkite, path: &str) -> Option<Option<Pixels>> {
    match app.media.pictures.borrow_mut().get(app, path) {
        Shown::Waiting => None,
        Shown::Failed => Some(None),
        Shown::Here(image, _) => Some(Some(image.pixels().clone())),
    }
}

/// How large a picture is, from the element that shows it: [`picture`] does not say it otherwise.
pub fn size_of(shown: &El) -> Option<(f32, f32)> {
    let (wide, tall) = shown.vis.cold.pixels.as_ref()?.size();
    (wide > 0 && tall > 0).then_some((wide as f32, tall as f32))
}

fn lost(app: &Snowkite) -> El {
    let words = text(t().session.feed.image.lost).font(sizes::SMALL).color(app.look.theme.colors.text_muted).wrap();
    row().role("note").label(t().session.feed.image.lost).w_full().h_full().items_center().justify_center().padding(sizes::SPACE_3).child(words.a11y_hidden())
}

/// The pictures the user sent with a message, on their side: a thumbnail each, opened large. `images` are the names the
/// server keeps them under.
pub fn user_pictures(app: &Snowkite, key: &str, session: &str, images: &[String]) -> El {
    let c = &app.look.theme.colors;
    row().key(key.to_owned()).w_full().flex_wrap().justify_end().gap(sizes::SPACE_1).children(images.iter().enumerate().map(|(index, name)| {
        user_picture(app, format!("{key}-{index}"), session, name, SurfaceFit::Fill)
            .size(122.0, 82.0)
            .clip_rounded(sizes::RADIUS_SM)
            .radius(sizes::RADIUS_SM)
            .border(1.0, c.line)
            .hover_border(c.accent)
            .focus_ring(2.0, 1.0, c.focus)
    }))
}

/// One of them could not be had.
pub fn user_picture_lost(app: &Snowkite, session: &str, name: &str) -> bool {
    matches!(app.media.pictures.borrow_mut().get(app, &attachment(session, name)), Shown::Failed)
}

/// One of them, in the size its caller gives.
pub fn user_picture(app: &Snowkite, key: String, session: &str, name: &str, fit: SurfaceFit) -> El {
    let words = &t().session.feed;
    let path = attachment(session, name);
    let viewed = Viewed {
        source: Source::Server(path.clone()),
        name: words.image_alt.to_owned(),
        kind: Kind::Picture,
        caption: String::new(),
        original: Original::Itself,
        back: key.clone(),
    };
    el().key(key)
        .role("button")
        .label(words.image_title)
        .help(words.image_title)
        .focusable(true)
        .cursor(Cursor::ZoomIn)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, viewed.clone(), tx))
        .children(picture(app, &path, words.image_alt, fit))
}

/// Pictures an agent made, sent by a session.
pub fn sent_pictures(app: &Snowkite, cx: &mut Cx<Snowkite>, key: &str, session: &str, files: &[SentFile], generated: &GeneratedPicture) -> El {
    let many = files.len() > 1;
    let cards = files
        .iter()
        .enumerate()
        .map(|(index, file)| Card { app, session, key: format!("{key}-{index}"), many, ratio: ratio_of(generated).unwrap_or(1.0) }.drawn(cx, file, generated, None))
        .collect::<Vec<_>>();
    shelf(key, many, cards)
}

/// The pictures being drawn or drawn by the agents of a session, side by side: each with the number of its row in the
/// conversation. `details` opens the thread of an agent.
pub fn gallery(app: &Snowkite, cx: &mut Cx<Snowkite>, key: &str, session: &str, runs: &[(u64, &Subagent)], details: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static) -> El {
    let details: Details = Rc::new(details);
    let many = runs.iter().map(|(_, run)| run.image.as_ref().map_or(1, |image| image.pictures.len().max(1))).sum::<usize>() > 1;
    let mut cards = vec![];
    for (id, run) in runs {
        let Some(image) = &run.image else { continue };
        let key = format!("{key}-{}", run.agent_id);
        let mut pictures = image.pictures.iter().enumerate();
        let first = pictures.next();
        if first.is_none() && run.status != SubagentStatus::Working {
            cards.push(missing(app, &key, session, run, &details));
            continue;
        }
        let asked = asked_ratio(&run.prompt) as f32;
        let card = |index: usize, ratio| Card { app, session, key: if index == 0 { key.clone() } else { format!("{key}-{index}") }, many, ratio };
        cards.push(match first {
            Some((_, picture)) => card(0, ratio_of(&picture.generated).unwrap_or(asked)).drawn(cx, &picture.file, &picture.generated, Some((*id, image.drawing))),
            None => card(0, asked).waiting(cx, *id, run, &details),
        });
        cards.extend(
            pictures.map(|(index, picture)| card(index, ratio_of(&picture.generated).unwrap_or(1.0)).drawn(cx, &picture.file, &picture.generated, None)).collect::<Vec<_>>(),
        );
    }
    shelf(key, many, cards)
}

type Details = Rc<dyn Fn(&mut Snowkite, &str, &mut Tx)>;

fn shelf(key: &str, many: bool, cards: Vec<El>) -> El {
    let all = if many { row().flex_wrap().items_start().gap(sizes::SPACE_4) } else { col() };
    all.key(key.to_owned()).w_full().py(sizes::SPACE_1).children(cards)
}

fn ratio_of(generated: &GeneratedPicture) -> Option<f32> {
    picture_ratio(generated.width.map(|side| side as f64), generated.height.map(|side| side as f64)).map(|ratio| ratio as f32)
}

fn name_of(app: &Snowkite, agent: &str) -> String {
    agent_name(agent, app.state.store.preferences().unwrap_or(&Preferences::default()))
}

fn shortened(prompt: &str) -> String {
    if js::len(prompt) <= PROMPT_SHOWN {
        return prompt.to_owned();
    }
    format!("{}…", prompt[..js::byte_at(prompt, PROMPT_SHOWN)].trim_end())
}

fn say(app: &mut Snowkite, session: &str, text: String, tx: &mut Tx) {
    let message = ClientMessage::Send { session_id: session.to_owned(), text, images: None, files: None, when: None };
    // refused when the server is away, and said
    app.act(tx, |desk| desk.send(&message));
}

/// Whether this window may send this message about the session.
fn can(app: &Snowkite, kind: &str, session: &str) -> bool {
    let machine = machine_of(session).and_then(|id| app.state.store.machine(id)).and_then(|machine| machine.scope.as_ref());
    scope::can(app.state.store.scope(), kind, machine)
}

/// One picture: its caption, its frame, its buttons.
struct Card<'a> {
    app: &'a Snowkite,
    session: &'a str,
    key: String,
    many: bool,
    ratio: f32,
}

impl Card<'_> {
    fn width(&self) -> f32 {
        let (width, height) = if self.many { AMONG } else { ALONE };
        width.min(height * self.ratio)
    }

    fn whole(&self, caption: El, frame: El, actions: El) -> El {
        let all = col().key(self.key.clone()).role("figure").min_w(0.0).gap(sizes::SPACE_2).child(caption).child(frame).child(actions);
        if self.many { all.w(self.width().max(176.0)).max_w_full() } else { all.w_full() }
    }

    fn frame(&self) -> El {
        let c = &self.app.look.theme.colors;
        el().key(format!("{}-frame", self.key))
            .w_full()
            .max_w(self.width())
            .aspect_ratio(self.ratio)
            .radius(sizes::RADIUS_MD)
            .clip_rounded(sizes::RADIUS_MD)
            .fill(c.canvas)
            .border(1.0, c.line)
    }

    fn caption(&self, by: El, meta: El, at_work: bool) -> El {
        let c = &self.app.look.theme.colors;
        let icon = icons::sized(icons::image(), sizes::ICON_SM).color(if at_work { c.working } else { c.text_muted });
        row().w_full().h(20.0).min_w(0.0).items_center().gap(sizes::SPACE_2).child(icon).child(by).child(meta.shrink().min_w(0.0))
    }

    /// `run`: the number and the state of the drawing it comes from, which gives way to it.
    fn drawn(&self, cx: &mut Cx<Snowkite>, file: &SentFile, generated: &GeneratedPicture, run: Option<(u64, bool)>) -> El {
        let (app, words) = (self.app, &t().session.feed.image);
        let c = &app.look.theme.colors;
        let by = (words.by)(&name_of(app, &generated.by));
        let kind = file.stored.as_deref().and_then(|stored| stored.rsplit('.').next()).map(str::to_uppercase);
        let sides = generated.width.zip(generated.height).filter(|(width, height)| width * height > 0).map(|(width, height)| format!("{width} × {height}"));
        let meta = [sides, kind, Some(format::size(locale(), file.size))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let strong = TextStyle { weight: sizes::MEDIUM, ..sizes::BODY };
        let caption = self.caption(text(by.clone()).font(strong).color(c.text), digits(text(meta).font(sizes::SMALL.mono()).color(c.text_muted)).truncate(), false);
        let Some(stored) = file.stored.as_deref() else {
            return self.whole(caption, self.frame().child(lost(app)), row());
        };
        let path = attachment(self.session, stored);
        let shown = app.media.pictures.borrow_mut().get(app, &path);
        let pixels = match &shown {
            Shown::Here(image, _) => Some(image.pixels().clone()),
            _ => None,
        };
        // one that cannot be read takes the place of the dots at once
        let dots = run.filter(|_| !matches!(shown, Shown::Failed)).and_then(|(id, drawing)| picture_field(app, &format!("{}-dots", self.key), id, drawing, pixels.as_ref(), cx));
        let name = if generated.prompt.is_empty() { by.clone() } else { generated.prompt.clone() };
        let from = download_path(self.session, stored, &file.title);
        let viewed = Viewed {
            source: Source::Server(path.clone()),
            name: name.clone(),
            kind: Kind::Picture,
            caption: by,
            original: Original::Download { path: from.clone(), title: file.title.clone() },
            back: format!("{}-open", self.key),
        };
        let large = viewed.clone();
        let body = match dots {
            Some(dots) => dots,
            None => el()
                .key(format!("{}-open", self.key))
                .role("button")
                .label(words.expand)
                .focusable(true)
                .cursor(Cursor::ZoomIn)
                .w_full()
                .h_full()
                .radius(sizes::RADIUS_MD)
                .focus_ring(2.0, -3.0, c.focus)
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, large.clone(), tx))
                .children(picture(app, &path, &name, SurfaceFit::Fit)),
        };
        let narrow = self.width() < NARROW;
        let button = |name: &str, words: &str, icon: El| {
            let button = if narrow {
                crate::kit::icon_button(format!("{}-{name}", self.key), words, icon).tone(Tone::Secondary)
            } else {
                Button::new(format!("{}-{name}", self.key), words).icon(icon)
            };
            button.small()
        };
        let title = file.title.clone();
        let expand = button("expand", words.expand, icons::maximize()).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, viewed.clone(), tx));
        let keep = button("download", words.download, icons::download()).on_press(move |_: &mut Snowkite, tx: &mut Tx| save_as(from.clone(), &title, tx));
        let again = (!generated.prompt.is_empty()).then(|| {
            let (session, ask) = (self.session.to_owned(), (words.again_text)(&file.title));
            crate::kit::icon_button(format!("{}-again", self.key), words.again, icons::refresh())
                .tone(Tone::Secondary)
                .small()
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| say(app, &session, ask.clone(), tx))
                .build(&app.look.theme)
        });
        let actions = row().w_full().min_h(24.0).items_center().gap(sizes::SPACE_2).child(expand.build(&app.look.theme)).child(keep.build(&app.look.theme)).children(again);
        self.whole(caption, self.frame().child(body), actions)
    }

    fn waiting(&self, cx: &mut Cx<Snowkite>, id: u64, run: &Subagent, details: &Details) -> El {
        let (app, words) = (self.app, &t().session.feed.image);
        let c = &app.look.theme.colors;
        let Some(image) = &run.image else { return el() };
        let name = name_of(app, &image.by);
        let state = if image.drawing { (words.drawing)(&name) } else { (words.preparing)(&name) };
        let by = details_link(&format!("{}-by", self.key), &state, run, details, app);
        let prompt = text(run.prompt.replace('\n', " ")).font(sizes::BODY).color(c.text_muted).truncate().help(run.prompt.clone());
        let dots = picture_field(app, &format!("{}-dots", self.key), id, image.drawing, None, cx);
        let stop = can(app, "stopWorker", self.session).then(|| {
            let message = ClientMessage::StopWorker { session_id: self.session.to_owned(), worker_id: run.agent_id.clone() };
            Button::new(format!("{}-stop", self.key), words.stop)
                .small()
                .icon(icons::stop())
                .help(words.stop_title)
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                    app.act(tx, |desk| desk.send(&message));
                })
                .build(&app.look.theme)
        });
        let relay = image.failures.last().map(|given| {
            let name = name_of(app, &given.by);
            let said = match given.cause {
                ImageFailureCause::Limit => (words.relay.limit)(&name),
                ImageFailureCause::SignedOut => (words.relay.signed_out)(&name),
                ImageFailureCause::NoImage => (words.relay.no_image)(&name),
                ImageFailureCause::Error | ImageFailureCause::Other(_) => (words.relay.error)(&name),
            };
            text(said).font(sizes::SMALL).color(c.text_muted).truncate().help(given.reason.clone())
        });
        let actions = row().w_full().min_h(24.0).items_center().gap(sizes::SPACE_2).children(stop).children(relay);
        self.whole(self.caption(by, prompt, true), self.frame().children(dots), actions)
    }
}

/// The state of a drawing, said as it changes, which opens what the agent does.
fn details_link(key: &str, words: &str, run: &Subagent, details: &Details, app: &Snowkite) -> El {
    let c = &app.look.theme.colors;
    let (agent, details) = (run.agent_id.clone(), details.clone());
    row()
        .key(key.to_owned())
        .role("button")
        .label(words.to_owned())
        .help(t().session.feed.image.details)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .radius(sizes::RADIUS_XS)
        .focus_ring(2.0, 1.0, c.focus)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| details(app, &agent, tx))
        .child(
            row()
                .key(format!("{key}-said"))
                .role("status")
                .label(words.to_owned())
                .child(text(words.to_owned()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).a11y_hidden()),
        )
}

fn advice(failure: Option<&ImageFailure>, name: &str) -> String {
    let words = &t().session.feed.image.advice;
    match failure.map(|failure| (&failure.cause, failure)) {
        None => words.stopped.to_owned(),
        Some((ImageFailureCause::Limit, _)) => words.limit.to_owned(),
        Some((ImageFailureCause::SignedOut, failure)) => (words.signed_out)(&sign_in_command(&failure.by), name),
        Some((ImageFailureCause::NoImage, _)) => words.no_image.to_owned(),
        Some((ImageFailureCause::Error | ImageFailureCause::Other(_), _)) => words.error.to_owned(),
    }
}

/// No picture came: why, and what can be done.
fn missing(app: &Snowkite, key: &str, session: &str, run: &Subagent, details: &Details) -> El {
    let words = &t().session.feed.image;
    let c = &app.look.theme.colors;
    let failures = run.image.as_ref().filter(|_| !run.report.is_empty()).map_or(&[][..], |image| &image.failures);
    let last = failures.last();
    let name = last.map(|last| name_of(app, &last.by)).unwrap_or_default();
    let asks = last.is_some_and(|last| matches!(last.cause, ImageFailureCause::Limit | ImageFailureCause::SignedOut));
    let title = match last {
        None => words.stopped.to_owned(),
        Some(_) if failures.len() > 1 => words.nobody.to_owned(),
        Some(last) => match last.cause {
            ImageFailureCause::Limit => (words.failed.limit)(&name),
            ImageFailureCause::SignedOut => (words.failed.signed_out)(&name),
            ImageFailureCause::NoImage => (words.failed.no_image)(&name),
            ImageFailureCause::Error | ImageFailureCause::Other(_) => (words.failed.error)(&name),
        },
    };
    let small = |said: String| text(said).font(sizes::SMALL).color(c.text_muted).wrap().wrap_anywhere().max_lines(4);
    let reasons = failures.iter().filter(|failure| failures.len() > 1 || failure.cause != ImageFailureCause::SignedOut).map(|failure| {
        let reason = if failure.cause == ImageFailureCause::SignedOut { words.not_signed_in.to_owned() } else { failure.reason.clone() };
        small(if failures.len() > 1 { format!("{}  {reason}", name_of(app, &failure.by)) } else { reason })
    });
    let (asked, retry) = (session.to_owned(), (words.retry_text)(&shortened(&run.prompt)));
    let mut actions = row().flex_wrap().gap(sizes::SPACE_2).pt(sizes::SPACE_2).child(
        Button::new(format!("{key}-retry"), words.retry)
            .small()
            .icon(icons::refresh())
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| say(app, &asked, retry.clone(), tx))
            .build(&app.look.theme),
    );
    // the setting that picks who draws is this computer's: nothing to choose for a session of a machine
    if asks && machine_of(session).is_none() && scope::can_set(app.state.store.scope(), "imageAgent") {
        let choose = Button::new(format!("{key}-choose"), words.choose).small().icon(icons::settings());
        actions = actions.child(
            choose
                .on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), Some("imageAgent"))))
                .build(&app.look.theme),
        );
    }
    if last.is_some() {
        let (agent, details) = (run.agent_id.clone(), details.clone());
        let more = Button::new(format!("{key}-details"), words.details).small().tone(Tone::Quiet);
        actions = actions.child(more.on_press(move |app: &mut Snowkite, tx: &mut Tx| details(app, &agent, tx)).build(&app.look.theme));
    }
    let (icon, tone) = match last {
        None => (icons::stop(), c.text_muted),
        Some(_) => (icons::alert(), if asks { c.permission } else { c.error }),
    };
    let said = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(sizes::SPACE_1)
        .child(text(title).font(sizes::STRONG).color(c.text).wrap())
        .children(reasons)
        .child(text(advice(last, &name)).font(sizes::SMALL).color(c.text_secondary).wrap())
        .child(actions);
    row()
        .key(key.to_owned())
        .role("status")
        .w_full()
        .max_w(ALONE.0)
        .items_start()
        .gap(sizes::SPACE_3)
        .padding(sizes::SPACE_3)
        .pr(sizes::SPACE_4)
        .radius(sizes::RADIUS_MD)
        .fill(c.node)
        .border(1.0, c.tint_2)
        .child(col().pt(2.0).child(icons::sized(icon, sizes::ICON_MD).color(tone)))
        .child(said)
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
