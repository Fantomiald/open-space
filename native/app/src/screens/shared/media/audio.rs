//! A sound in a conversation, played where it is, one at a time (`src/command/AudioPlayer.tsx`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Cursor, El, MediaStream, Player, PlayerState, TextStyle, Tx, col, row, text};
use snowkite_core::help::format;
use snowkite_core::net::link::Link;
use snowkite_core::words::t;

use super::load::{Fetch, Shelved};
use super::locale;
use crate::Snowkite;
use crate::desktop::files::save_as;
use crate::icons;
use crate::kit::{Slider, Tone, digits, icon_button};
use crate::theme::sizes;

/// The sounds kept once they are out of sight. The one that plays is never dropped.
const KEPT: usize = 16;

struct Sound {
    fetch: Fetch,
    player: Option<Player>,
    /// asked to play before it came
    wanted: bool,
    drawn: Option<(PlayerState, u64)>,
}

#[derive(Default)]
pub(super) struct Sounds {
    kept: Shelved<Sound>,
}

fn type_of(path: &str) -> (&'static str, String) {
    let extension = path.split('?').next().unwrap_or_default().rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let mime = match extension.as_str() {
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "webm" => "audio/webm",
        _ => "audio/wav",
    };
    (mime, extension)
}

impl Sound {
    fn playing(&self) -> bool {
        self.wanted || self.player.as_ref().is_some_and(Player::is_playing)
    }

    fn failed(&self) -> bool {
        self.fetch.failed() || self.player.as_ref().is_some_and(|player| matches!(player.state(), PlayerState::Failed(_)))
    }
}

impl Sounds {
    // ponytail: the whole file is fetched when its player is first drawn, to say how long it lasts; ask for its head
    // only if long recordings become common
    fn get(&mut self, app: &Snowkite, path: &str) -> &Sound {
        self.kept.draw(path, || Sound { fetch: Fetch::queue(app, path), player: None, wanted: false, drawn: None })
    }

    fn toggle(&mut self, path: &str) {
        let playing = self.kept.get(path).is_some_and(Sound::playing);
        for (_, sound) in self.kept.iter_mut() {
            sound.wanted = false;
            if let Some(player) = &sound.player {
                player.pause();
            }
        }
        let Some(sound) = self.kept.get_mut(path).filter(|_| !playing) else { return };
        match &sound.player {
            Some(player) => player.play(),
            None => sound.wanted = true,
        }
    }

    fn seek(&mut self, path: &str, seconds: f64) {
        if let Some(player) = self.kept.get(path).and_then(|sound| sound.player.as_ref()) {
            player.seek(seconds);
        }
    }

    pub fn poll(&mut self, link: Option<&Link>, tx: &mut Tx) -> bool {
        let mut changed = false;
        self.kept.make_room(KEPT, Instant::now(), Sound::playing);
        self.kept.fetch(link, tx, |sound| &mut sound.fetch);
        for (path, sound) in self.kept.iter_mut() {
            changed |= sound.fetch.poll(tx);
            if let (Fetch::Here(bytes), None) = (&sound.fetch, &sound.player) {
                let (mime, extension) = type_of(path);
                let player = Player::audio_stream(MediaStream::from_bytes(bytes.clone(), mime, extension));
                if std::mem::take(&mut sound.wanted) {
                    player.play();
                }
                sound.player = Some(player);
                // it holds them itself
                sound.fetch = Fetch::Here(Arc::from(&[][..]));
            }
            if sound.failed() {
                sound.wanted = false;
            }
            let Some(player) = &sound.player else { continue };
            let state = player.state();
            if matches!(state, PlayerState::Loading | PlayerState::Playing) {
                tx.wake_after(Duration::from_millis(100));
            }
            let now = Some((state, (player.time() * 10.0) as u64));
            changed |= sound.drawn != now;
            sound.drawn = now;
        }
        changed
    }

    pub fn forget_failures(&mut self) {
        self.kept.retain(|sound| !sound.fetch.failed());
    }
}

fn clock(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    let (hours, minutes, rest) = (whole / 3600, whole % 3600 / 60, whole % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{rest:02}") } else { format!("{minutes}:{rest:02}") }
}

/// The sound at `path`, kept under its `title` from `download` (both addresses of `snowkite_core::net::files`).
pub fn audio_player(app: &Snowkite, key: &str, path: &str, download: &str, title: &str, size: u64) -> El {
    let words = &t().session.feed.files;
    let c = &app.look.theme.colors;
    let mut sounds = app.media.sounds.borrow_mut();
    let sound = sounds.get(app, path);
    let (failed, playing) = (sound.failed(), sound.playing());
    let duration = sound.player.as_ref().and_then(Player::duration).filter(|duration| duration.is_finite() && *duration > 0.0);
    let time = sound.player.as_ref().map_or(0.0, Player::time).min(duration.unwrap_or(0.0));
    let mut play = row().key(format!("{key}-play")).role("button").label(if playing { words.pause } else { words.listen }).size(40.0, 40.0).items_center().justify_center();
    play = play.radius(20.0).fill(c.accent).focus_ring(2.0, 2.0, c.focus).child(icons::sized(if playing { icons::pause() } else { icons::play() }, sizes::ICON_MD).color(c.canvas));
    play = if failed {
        play.disabled(true).opacity(0.4)
    } else {
        let path = path.to_owned();
        play.help(if playing { words.pause } else { words.listen })
            .focusable(true)
            .cursor(Cursor::Pointer)
            .hover_brightness(1.1)
            .on_press(move |app: &mut Snowkite, _: &mut Tx| app.media.sounds.get_mut().toggle(&path))
    };
    let said = if failed { words.unplayable.to_owned() } else { format!("{} / {} · {}", clock(time), duration.map_or("-".to_owned(), clock), format::size(locale(), size)) };
    let sought = path.to_owned();
    let seek = Slider::new(&format!("{key}-seek"), words.seek, time as f32, 0.0..=duration.unwrap_or(1.0) as f32)
        .step(0.1)
        .said(clock(time))
        .disabled(duration.is_none() || failed)
        .wide()
        .on_change(move |app: &mut Snowkite, value, _| app.media.sounds.get_mut().seek(&sought, f64::from(value)))
        .build(&app.look.theme);
    let (from, name) = (download.to_owned(), title.to_owned());
    let keep =
        icon_button(format!("{key}-download"), words.download, icons::download()).tone(Tone::Quiet).on_press(move |_: &mut Snowkite, tx: &mut Tx| save_as(from.clone(), &name, tx));
    let body = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title.to_owned()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).truncate())
        .child(seek)
        .child(digits(text(said).font(sizes::SMALL).color(if failed { c.error } else { c.text_muted })).truncate());
    row()
        .key(key.to_owned())
        .role("group")
        .label(title.to_owned())
        .w_full()
        .max_w(sizes::MEDIA_WIDTH)
        .items_center()
        .gap(sizes::SPACE_3)
        .pl(sizes::SPACE_2)
        .pr(sizes::SPACE_3)
        .py(sizes::SPACE_2)
        .radius(sizes::RADIUS_MD)
        .fill(c.canvas)
        .border(1.0, c.line)
        .child(play)
        .child(body)
        .child(keep.build(&app.look.theme))
}

#[cfg(test)]
mod tests {
    use snowkite_core::words::t;

    use super::{audio_player, clock};
    use crate::screens::shared::media::testing::{Server, all_come, click, draw, until, window};

    /// One second of silence, as a wav.
    fn silence() -> Vec<u8> {
        let (rate, size) = (8000_u32, 16_000_u32);
        let mut wav = [&b"RIFF"[..], &(36 + size).to_le_bytes(), b"WAVEfmt ", &16_u32.to_le_bytes(), &1_u16.to_le_bytes(), &1_u16.to_le_bytes()].concat();
        wav.extend([&rate.to_le_bytes()[..], &(rate * 2).to_le_bytes(), &2_u16.to_le_bytes(), &16_u16.to_le_bytes(), b"data", &size.to_le_bytes()].concat());
        wav.resize(wav.len() + size as usize, 0);
        wav
    }

    #[test]
    fn the_time_is_read_as_on_a_player() {
        for (seconds, said) in [(0.0, "0:00"), (59.9, "0:59"), (61.0, "1:01"), (3725.0, "1:02:05")] {
            assert_eq!(clock(seconds), said);
        }
    }

    #[test]
    fn one_sound_plays_at_a_time() {
        let wav = silence();
        let server = Server::start(&[("/attachments/a.wav", &wav), ("/attachments/b.wav", &wav)]);
        let mut rt =
            window(Some(server.link()), |app, _| rune::col().children(["a", "b"].map(|name| audio_player(app, name, &format!("/attachments/{name}.wav"), "/x", name, 16_044))));
        let ready = |app: &crate::Snowkite| app.media.sounds.borrow().kept.values().filter(|sound| sound.player.is_some()).count() == 2;
        until(&mut rt, "both sounds", ready);
        let playing = |rt: &rune::Runtime<crate::Snowkite>, path: &str| rt.state.media.sounds.borrow().kept.get(path).unwrap().playing();
        click(&mut rt, "a-play");
        assert!(playing(&rt, "/attachments/a.wav"));
        click(&mut rt, "b-play");
        assert!(playing(&rt, "/attachments/b.wav") && !playing(&rt, "/attachments/a.wav"), "the first one goes on");
        click(&mut rt, "b-play");
        assert!(!playing(&rt, "/attachments/b.wav"));
    }

    #[test]
    fn a_view_of_more_sounds_than_are_kept_asks_for_each_once() {
        const MANY: usize = 40;
        let (wav, names) = (silence(), (0..MANY).map(|n| format!("/attachments/{n}.wav")).collect::<Vec<_>>());
        let server = Server::start(&names.iter().map(|name| (name.as_str(), &wav[..])).collect::<Vec<_>>());
        let mut rt =
            window(Some(server.link()), |app, _| rune::col().children((0..MANY).map(|n| audio_player(app, &format!("s{n}"), &format!("/attachments/{n}.wav"), "/x", "a", 16_044))));
        all_come(&mut rt, &server, MANY, |app| app.media.sounds.borrow().kept.values().filter(|sound| sound.player.is_some()).count());
    }

    #[test]
    fn a_sound_that_cannot_be_had_says_so() {
        let mut rt = window(None, |app, _| audio_player(app, "a", "/attachments/a.wav", "/x", "a", 3));
        draw(&mut rt);
        assert!(rt.accessibility_json().to_string().contains(t().session.feed.files.unplayable));
        click(&mut rt, "a-play");
        assert!(!rt.state.media.sounds.borrow().kept.get("/attachments/a.wav").unwrap().playing());
    }
}
