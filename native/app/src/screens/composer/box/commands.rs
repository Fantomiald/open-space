//! What Snowkite's own commands do (`src/command/ownCommands.ts`); their list and how they are typed are in
//! `snowkite_core::state::thread::commands`.

use rune::{FileDialogOptions, Tx};
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::{ClientMessage, PermissionMode};
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::rules::tags::parse_tags;
use snowkite_core::state::desk::{NewSessionDraft, PanelView, SettingsSection, ToastKind};
use snowkite_core::state::thread::commands::OwnName;
use snowkite_core::state::thread::feed::{Heading, answer_from_end, conversation_markdown};
use snowkite_core::words::t;

use super::above::clock;
use super::send::tell;
use super::{say, session};
use crate::Snowkite;
use crate::desktop::files::open_link;
use crate::screens::shared::marks::can;

const CLAUDE_CODE_CHANGELOG: &str = "https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md";
const MAX_NAME: usize = 40;

/// Does it for the session `id` (none: from the palette without one, for the commands that need none). False when the
/// command stays typed: "/rename" alone, or the server not there.
pub(super) fn run(app: &mut Snowkite, name: OwnName, argument: &str, id: Option<&str>, tx: &mut Tx) -> bool {
    let asked = match name {
        OwnName::Login => Some("claudeLogin"),
        OwnName::RemoteControl => Some("remoteControl"),
        OwnName::Secret => Some("secrets"),
        _ => None,
    };
    // a linked device has no account to sign in, no Remote Control, no keys to give
    if asked.is_some_and(|asked| !can(&app.state.store, asked, None)) {
        app.act(tx, |desk| desk.toast(ToastKind::Error, t().common.notices.not_from_phone));
        return true;
    }
    let current = id.and_then(|id| session(app, id)).cloned();
    match name {
        OwnName::Stats => app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Usage), Some("rewind"))),
        OwnName::Status => app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::About), None)),
        OwnName::Help => app.act(tx, |desk| desk.open_palette(Some("/"))),
        OwnName::ReleaseNotes => {
            open_link(CLAUDE_CODE_CHANGELOG, tx);
        }
        // both on the account's row, where it shows how it goes; signing out asks first there
        OwnName::Login => app.act(tx, |desk| {
            desk.open_settings(true, Some(SettingsSection::Accounts), None);
            desk.send(&ClientMessage::ClaudeLogin);
        }),
        OwnName::Logout => app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None)),
        OwnName::Resume => {
            let (cwd, machine) = current.map(|session| (session.cwd, session.machine)).unwrap_or_default();
            app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft { resume_in: Some(cwd), machine, ..NewSessionDraft::default() })));
        }
        _ => {
            let Some(session) = current else { return false };
            return in_session(app, name, argument, &session, tx);
        }
    }
    true
}

fn in_session(app: &mut Snowkite, name: OwnName, argument: &str, session: &snowkite_core::protocol::Session, tx: &mut Tx) -> bool {
    let session_id = session.id.clone();
    let words = |text: String| ClientMessage::Send { session_id: session.id.clone(), text, images: None, files: None, when: None };
    match name {
        OwnName::Tag => tell(app, &ClientMessage::Tags { session_id, tags: parse_tags(argument) }, tx),
        OwnName::SessionTag => tell(app, &words(t().common.session_tag_prompt.to_owned()), tx),
        OwnName::Rename => !argument.is_empty() && tell(app, &ClientMessage::Rename { session_id, name: js::head(argument, MAX_NAME) }, tx),
        OwnName::Plan => {
            let plan = ClientMessage::Tune { session_id, model: None, effort: None, ultracode: None, fast_mode: None, permission_mode: Some(PermissionMode::Plan), options: None };
            tell(app, &plan, tx) && (argument.is_empty() || tell(app, &words(argument.to_owned()), tx))
        }
        OwnName::Review => tell(app, &words(if argument.is_empty() { "/code-review".to_owned() } else { format!("/code-review {argument}") }), tx),
        OwnName::RemoteControl => tell(app, &ClientMessage::RemoteControl { session_id, enabled: session.remote.is_none() }, tx),
        OwnName::Stop => tell(app, &ClientMessage::Interrupt { session_id }, tx),
        OwnName::Diff => {
            app.act(tx, |desk| desk.set_panel(&session.id, PanelView::Changes));
            true
        }
        OwnName::Cost => {
            app.act(tx, |desk| desk.set_panel(&session.id, PanelView::Inspect(snowkite_core::protocol::InspectView::Usage)));
            true
        }
        OwnName::Fork => {
            app.act(tx, |desk| desk.duplicate(&session.id));
            true
        }
        OwnName::Secret => {
            let named = argument.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && argument.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            app.act(tx, |desk| desk.open_secrets(Some(&session.id), if named { argument } else { "" }));
            true
        }
        OwnName::Copy => {
            let digits: String = argument.chars().take_while(char::is_ascii_digit).collect();
            let answer = answer_from_end(app.state.items(&session.id), digits.parse().unwrap_or(1)).map(str::to_owned);
            let words = &t().composer.composer;
            say(app, &session.id, if answer.is_some() { words.copied } else { words.nothing_to_copy }, tx);
            if let Some(answer) = answer {
                tx.copy(answer);
            }
            true
        }
        OwnName::Export => {
            let name = display_name(&session.name, session.title.as_deref()).to_owned();
            let heading = Heading { name: &name, folder: &home_relative(&session.cwd), you: t().composer.composer.you, clock: &clock(app) };
            let markdown = conversation_markdown(app.state.items(&session.id), &heading);
            // the page downloads it; a program asks where
            let options = FileDialogOptions { file_name: Some(format!("{}.md", name.replace(['/', '\\', ':'], "-"))), ..FileDialogOptions::default() };
            tx.save_file(options, move |app: &mut Snowkite, result, tx| {
                let written = match result {
                    Ok(Some(path)) => std::fs::write(path, &markdown).map_err(|error| error.to_string()),
                    Ok(None) => Ok(()),
                    Err(error) => Err(error.to_string()),
                };
                if let Err(why) = written {
                    app.warn(&why, tx);
                }
            });
            true
        }
        _ => false,
    }
}
