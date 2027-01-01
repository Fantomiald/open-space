//! The settings and their own search (`src/command/SettingsDialog.tsx`): what is on the side, the section shown, and
//! what its changes become.
//!
//! The sections of the other screens are drawn in here by theirs: `settings::links`, `settings::tags`, `accounts`,
//! `usage` and `palette`. A section that changes a setting reads [`draft`] and writes with [`change`]: everything is
//! saved together, a moment after the last change. [`look`] has the rows and the groups, for them to look the same.

mod app_icon;
mod banner;
mod draft;
pub mod folders;
mod frame;
mod logs;
pub mod look;
mod memory;
mod preview;
mod rows;
mod studio;
mod style;
#[cfg(test)]
mod tests;
mod wallpaper;

use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};
use rune_kit::headless::Hsv;
use snowkite_core::protocol::{self, ClientMessage, ComputerApp, Message, PlaceWait, Preferences, TerminalChoice};
use snowkite_core::state::desk::{self, SettingsSection, ToastKind};
use snowkite_core::state::list::settings_index::{self, SettingsSection as Listed};
use snowkite_core::state::store::scope::is_limited;
use snowkite_core::state::teams::agents::claude_found;
use snowkite_core::state::{Change, accounts, store};
use snowkite_core::words::t;

use crate::kit::autosave::Saving;
use crate::kit::{Copied, Typed};
use crate::theme::Theme;
use crate::{Place, Snowkite};

pub use banner::pressed as banner_pressed;
use draft::Draft;

/// How long a row stays lit before it fades, in seconds.
const LIT: f64 = 0.64;

#[derive(Default)]
pub struct Settings {
    /// none until the settings were opened; kept after they close while it is not saved
    draft: Option<Draft>,
    pub(super) fields: Fields,
    wallpaper: wallpaper::Adding,
    studio: studio::Typing,
    /// the theme last chosen could not be read
    unread_theme: bool,
    /// the section and the row shown, none while closed
    shown: Option<(SettingsSection, Option<String>)>,
    /// the group in sight, of a section with tabs: the first one while none
    group: Option<&'static str>,
    /// on a narrow window: a section, in place of the menu
    in_section: bool,
    /// the row a search led to, and until when it is lit
    lit: Option<(String, f64)>,
    /// the logs were asked for on this connection
    logs: bool,
    memory: memory::Memory,
    places: Option<Places>,
    terminals: Vec<TerminalChoice>,
    /// how many are linked
    devices: usize,
    /// the apps of the Mac agreed to for good
    computer_apps: Vec<ComputerApp>,
    /// "Add an account" was pressed: the accounts' screen draws the dialog, and closes it here
    pub adding: bool,
}

/// What is typed and open. Not in the draft: a field may still be drawn in the frame that closes the settings.
#[derive(Default)]
pub struct Fields {
    query: TextEdit,
    /// the menu or the colour that is open, by its key
    open: Option<String>,
    live: Typed,
    agent_note: TextEdit,
    auto_tag_rule: TextEdit,
    git_rule: TextEdit,
    git_pull_rule: TextEdit,
    kept_sites: TextEdit,
    response_language: TextEdit,
    hooks_address: TextEdit,
    journal_folder: TextEdit,
    automata_folder: TextEdit,
    branch_prefix: TextEdit,
    worktrees_folder: TextEdit,
    other_folder: TextEdit,
    style_name: TextEdit,
    more_colors: bool,
    /// the colours of the style are being changed
    recolors: bool,
    /// the light styles are listed, or the dark ones; none: those like the one shown
    light_styles: Option<bool>,

    hsv: Hsv,
    hex: TextEdit,
    copied: Copied,
    copied_ngrok: Copied,
    copied_tunnel: Copied,
}

impl Fields {
    /// Shows what the draft holds, but in a field that already says it.
    fn follow(&mut self, now: &Preferences) {
        let claude = now.claude.as_ref().and_then(|claude| claude.language.clone());
        let own = now.custom_styles.iter().flatten().find(|style| Some(&style.id) == now.custom_style_id.as_ref()).map(|style| style.name.clone());
        let sites = now.kept_sites.as_ref().map(|sites| sites.join("\n"));
        for (edit, value) in [
            (&mut self.agent_note, now.agent_note.clone()),
            (&mut self.auto_tag_rule, now.auto_tag_rule.clone()),
            (&mut self.git_rule, now.git_rule.clone()),
            (&mut self.git_pull_rule, now.git_pull_rule.clone()),
            (&mut self.kept_sites, sites),
            (&mut self.response_language, claude),
            (&mut self.hooks_address, now.hooks_address.clone()),
            (&mut self.journal_folder, now.journal_folder.clone()),
            (&mut self.automata_folder, now.automata_folder.clone()),
            (&mut self.branch_prefix, now.branch_prefix.clone()),
            (&mut self.worktrees_folder, now.worktrees_folder.clone()),
            (&mut self.style_name, own),
        ] {
            let value = value.unwrap_or_default();
            if edit.text != value {
                edit.replace_text(&value);
            }
        }
    }
}

/// The places of the live sessions, as the server last said.
struct Places {
    live: u64,
    max: u64,
    shared: u64,
    locked: bool,
    memory: u64,
    waiting: Vec<PlaceWait>,
}

/// What a frame of the settings is drawn from.
struct Page<'a> {
    app: &'a Snowkite,
    theme: &'a Theme,
    now: &'a Preferences,
    /// the width of the window
    width: f32,
    /// what a wide row has, about
    room: f32,
    /// a search shows what it found, whatever it depends on
    searching: bool,
    /// what is open over the page
    layer: Vec<El>,
}

impl Page<'_> {
    fn is_open(&self, key: &str) -> bool {
        self.app.settings.fields.open.as_deref() == Some(key)
    }
}

/// The settings as they are being changed, none while they are closed.
pub fn draft(app: &Snowkite) -> Option<&Preferences> {
    app.settings.draft.as_ref().map(|draft| &draft.now)
}

/// Changes them: saved a moment later, with whatever else changed.
pub fn change(app: &mut Snowkite, tx: &mut Tx, edit: impl FnOnce(&mut Preferences)) {
    let Some(draft) = &mut app.settings.draft else { return };
    edit(&mut draft.now);
    draft.save.changed(&draft.now, tx);
}

/// The same section, by the name the search gives it.
fn listed(section: SettingsSection) -> Listed {
    let at = SettingsSection::ALL.iter().position(|one| *one == section).unwrap_or_default();
    Listed::ALL[at]
}

fn desked(section: Listed) -> SettingsSection {
    let at = Listed::ALL.iter().position(|one| *one == section).unwrap_or_default();
    SettingsSection::ALL[at]
}

/// The sections this window shows.
fn sections(app: &Snowkite) -> Vec<SettingsSection> {
    settings_index::sections_shown(app.state.store.scope(), &Listed::ALL)
        .into_iter()
        .map(desked)
        .filter(|section| *section != SettingsSection::Claude || claude_found(&app.state.store))
        .collect()
}

/// Sends what changed. What a server that is not there cannot take stays here.
fn save(app: &Snowkite, sent: &Preferences, next: &Preferences) -> Saving {
    if let Some(why) = draft::refusal(next) {
        return Saving::Refused(why);
    }
    let changes = draft::changes(app.state.store.scope(), sent, next);
    if changes == Preferences::default() {
        return Saving::Sent;
    }
    let message = serde_json::to_value(ClientMessage::Preferences { preferences: Box::new(changes) });
    let left = app.connected && message.is_ok_and(|message| app.outbox.send(&message));
    if left { Saving::Sent } else { Saving::Away(t().settings.no_server.to_owned()) }
}

/// Saves what is left when the settings close. What cannot be is said, and is still there when they open again.
fn leave(app: &mut Snowkite, tx: &mut Tx) {
    let Some(mut draft) = app.settings.draft.take() else { return };
    let mut why = None;
    let sent = draft.sent.clone();
    let saved = draft.save.flush(&draft.now, tx, |next| {
        let saving = save(app, &sent, next);
        if let Saving::Refused(said) | Saving::Away(said) = &saving {
            why = Some(said.clone());
        }
        saving
    });
    if saved {
        return;
    }
    app.settings.draft = Some(draft);
    if let Some(why) = why {
        app.act(tx, |desk| desk.toast(ToastKind::Error, &why));
    }
}

/// Asks for the logs while their section is shown, and again after a reconnection.
fn follow_logs(app: &mut Snowkite) {
    let ui = app.state.desk.ui();
    let wanted = ui.settings_open && ui.settings_section == SettingsSection::Logs && app.connected;
    if wanted != app.settings.logs {
        app.settings.logs = wanted;
        let message = if wanted { ClientMessage::GetLogs } else { ClientMessage::StopLogs };
        // gone: the server that comes back is asked again
        let _ = serde_json::to_value(message).is_ok_and(|message| app.outbox.send(&message));
    }
}

/// Asks for what the section shown needs.
fn follow(app: &mut Snowkite) {
    follow_logs(app);
    memory::follow(app);
}

/// The settings were opened, closed, or brought to a section or a row.
fn turned(app: &mut Snowkite, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    if !ui.settings_open {
        if app.settings.shown.take().is_some() {
            (app.settings.adding, app.settings.fields.open) = (false, None);
            leave(app, tx);
        }
        follow(app);
        return;
    }
    let there = sections(app);
    let (section, asked) = (ui.settings_section, ui.settings_row.clone());
    if !there.contains(&section)
        && let Some(first) = there.first().copied()
    {
        // it was taken from this window meanwhile
        app.act(tx, |desk| desk.open_settings(true, Some(first), None));
        return;
    }
    let now = (section, asked);
    let opened = app.settings.shown.is_none();
    if opened {
        open(app, tx);
    }
    if app.settings.shown.as_ref() != Some(&now) {
        let same = app.settings.shown.as_ref().is_some_and(|(before, _)| *before == section);
        if !same {
            app.settings.group = None;
        }
        app.settings.in_section = if opened { section != SettingsSection::General || now.1.is_some() } else { true };
        match &now.1 {
            Some(asked) => {
                app.settings.lit = Some((asked.clone(), tx.clock() + LIT));
                tx.wake_at(tx.clock() + LIT);
                tx.scroll_center_in_instant(frame::SCROLLER, format!("setting-{asked}"));
            }
            None if !same => tx.scroll_to_instant(frame::SCROLLER, 0.0, 0.0),
            None => {}
        }
        app.settings.fields.open = None;
        // what was asked for is shown, not what an earlier search found
        app.settings.fields.query.clear();
        app.settings.shown = Some(now);
    }
    follow(app);
}

fn open(app: &mut Snowkite, tx: &mut Tx) {
    app.settings.fields = Fields::default();
    start(app);
    if !is_limited(app.state.store.scope()) {
        // the folders to offer are those of the computer
        let _ = serde_json::to_value(ClientMessage::SuggestRoots).is_ok_and(|message| app.outbox.send(&message));
    }
    // its keys (Escape, Cmd+F) are its own from the start
    tx.focus_when_shown(frame::ROOT, false);
}

/// A draft from the settings, unless one waits to be saved.
fn start(app: &mut Snowkite) {
    if app.settings.draft.as_ref().is_none_or(Draft::is_saved) {
        app.settings.draft = Draft::new(&app.state.store);
    }
    if let Some(draft) = &app.settings.draft {
        app.settings.fields.follow(&draft.now);
    }
}

/// The server said its settings.
fn told(app: &mut Snowkite, tx: &mut Tx) {
    if app.settings.shown.is_some() && app.settings.draft.is_none() {
        start(app);
        return;
    }
    let typing = app.settings.shown.is_some() && tx.text_focused();
    let Some(draft) = &mut app.settings.draft else { return };
    if draft.follow(&app.state.store, typing) {
        app.settings.fields.follow(&draft.now);
        draft.save.start(draft.sent.clone());
        draft.save.changed(&draft.now, tx);
    }
}

pub(super) fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_settings(false, None, None));
}

pub fn open_studio(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    studio::open(app, Some(desk::Studio::On(id.to_owned())), tx);
}

/// Shows a section from its top, out of the search.
pub(super) fn go_to(app: &mut Snowkite, section: SettingsSection, tx: &mut Tx) {
    app.settings.fields.query.clear();
    app.act(tx, |desk| desk.open_settings(true, Some(section), None));
    app.settings.in_section = true;
    tx.scroll_into_view(format!("settings-to-{}", listed(section).key()));
}

/// Escape and Cmd+F, wherever the keyboard is in the settings but in a field.
fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let find = event.mods.cmd && !event.mods.shift && !event.mods.alt && matches!(event.key, Key::Command('f'));
    if event.key == Key::Escape {
        close(app, tx);
        return true;
    }
    if find {
        app.settings.in_section = false;
        tx.focus_when_shown(frame::SEARCH, false);
        tx.select_all_text(frame::SEARCH);
    }
    find
}

/// Whether something else is open over the settings: its keys are its own.
fn covered(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.palette.is_some()
        || ui.usage_open
        || ui.whats_new_open
        || ui.secrets.is_some()
        || ui.mod_settings.is_some()
        || ui.trust.is_some()
        || ui.branches_for.is_some()
        || ui.board_open
        || ui.studio.is_some()
}

impl Place for Settings {
    /// In place of the sessions, below the header.
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        frame::view(app, cx)
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        studio::view(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) | Change::Store(store::Change::Device) => turned(app, tx),
            Change::Store(store::Change::Preferences) => told(app, tx),
            Change::Accounts(accounts::Change::Memory) => memory::listed(app),
            Change::Store(store::Change::Server) => {
                // each connection is asked anew
                app.settings.logs = false;
                follow(app);
            }
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, text: &str, _: &mut Tx) {
        if !["places", "terminals", "devices", "computerApps"].iter().any(|kind| text.contains(&format!("\"t\":\"{kind}\""))) {
            return;
        }
        match protocol::parse(text) {
            Some(Message::Places { live, max, shared, locked, memory, waiting }) => app.settings.places = Some(Places { live, max, shared, locked, memory, waiting }),
            Some(Message::Terminals { choices }) => app.settings.terminals = choices,
            Some(Message::Devices { state }) => app.settings.devices = state.devices.len(),
            Some(Message::ComputerApps { apps }) => app.settings.computer_apps = apps,
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let added = wallpaper::poll(app, tx) | (tx.window_key().is_none_or(|key| key == crate::MAIN) && studio::poll(app, tx));
        let fields = &mut app.settings.fields;
        let mut changed = added | fields.copied.poll(now) | fields.copied_ngrok.poll(now) | fields.copied_tunnel.poll(now);
        if app.settings.lit.as_ref().is_some_and(|(_, until)| tx.clock() >= *until) {
            app.settings.lit = None;
            changed = true;
        }
        if let Some(mut draft) = app.settings.draft.take() {
            let sent = draft.sent.clone();
            let mut left = false;
            changed |= draft.save.poll(&draft.now, tx, |next| {
                let saving = save(app, &sent, next);
                left = matches!(saving, Saving::Sent);
                saving
            });
            if left {
                draft.sent = draft.now.clone();
            }
            // closed before it could be saved, and now it is
            if app.settings.shown.is_some() || !draft.is_saved() {
                app.settings.draft = Some(draft);
            }
        }
        changed
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        app.settings.shown.is_some() && tx.window_key() == Some(crate::MAIN) && !covered(app) && key(app, event, tx)
    }
}
