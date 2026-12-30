//! A name written in its line: a session's, or a section's.

use rune::{El, InputBudget, Key, KeyEvent, TextEdit, Tx, row};
use rune_kit::headless::text_field::TextField;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::rules::js;
use snowkite_core::rules::list_sections::rename_section;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::words::t;

use super::{lines, send_sections, session};
use crate::Snowkite;
use crate::screens::pipelines::room;
use crate::theme::sizes;

const LONGEST: usize = 40;
const FIELD: &str = "list-name";

#[derive(Debug, Clone, PartialEq)]
pub enum Named {
    Session(String),
    Run(String),
    Section(String),
}

impl Named {
    fn longest(&self) -> usize {
        if matches!(self, Self::Run(_)) { room::NAME_MAX } else { LONGEST }
    }
}

/// What is typed is here and nowhere else: what the server says meanwhile does not touch it.
#[derive(Default)]
pub struct Naming {
    pub of: Option<Named>,
    edit: TextEdit,
}

pub fn start(app: &mut Snowkite, of: Named, tx: &mut Tx) {
    let name = match &of {
        Named::Session(id) => session(app, id).map(|session| display_name(&session.name, session.title.as_deref()).to_owned()),
        Named::Run(id) => room::run_name(app, id),
        Named::Section(id) => lines::sections(app).sections.into_iter().find(|section| &section.id == id).map(|section| section.name),
    };
    let Some(name) = name else { return };
    app.sessions.naming = Naming { edit: TextEdit::new(js::head(&name, of.longest())), of: Some(of) };
    tx.focus_when_shown(FIELD, true);
}

fn end(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(Named::Section(_)) = app.sessions.naming.of.take() {
        app.act(tx, |desk| desk.name_section(None));
    }
}

/// Keeps the name. When the server is away it says so and the field stays, with its text.
fn save(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let typed = js::trim(&app.sessions.naming.edit.text).to_owned();
    let sent = match app.sessions.naming.of.clone() {
        None => return false,
        Some(Named::Session(id)) => match session(app, &id) {
            Some(session) if !typed.is_empty() && typed != display_name(&session.name, session.title.as_deref()) => {
                app.act(tx, |desk| desk.send(&ClientMessage::Rename { session_id: id, name: typed }))
            }
            _ => true,
        },
        Some(Named::Run(id)) => {
            let same = typed.is_empty() || room::run_name(app, &id).is_none_or(|name| name == typed);
            same || app.act(tx, |desk| desk.send(&ClientMessage::RenameTeamRun { run_id: id, name: typed }))
        }
        Some(Named::Section(id)) => {
            let current = lines::sections(app);
            send_sections(app, &current, rename_section(&current, &id, &typed), tx)
        }
    };
    if sent {
        end(app, tx);
    }
    sent
}

pub fn field(app: &Snowkite, label: &str) -> El {
    let c = &app.look.theme.colors;
    let longest = app.sessions.naming.of.as_ref().map_or(LONGEST, Named::longest);
    let field = TextField::input(&app.sessions.naming.edit, sizes::SMALL)
        .key(FIELD)
        .label(label)
        .on_edit(|app: &mut Snowkite| &mut app.sessions.naming.edit)
        .on_submit(|app: &mut Snowkite, tx: &mut Tx| {
            if save(app, tx) {
                tx.focus("list", true);
            }
        })
        .on_blur(|app: &mut Snowkite, tx: &mut Tx| {
            save(app, tx);
        })
        .on_key(|app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            if event.key != Key::Escape {
                return false;
            }
            end(app, tx);
            tx.focus("list", true);
            true
        });
    let input = field.build().color(c.text).no_focus_ring().select_all_on_focus(true).input_budget(InputBudget::utf16_user(longest)).spellcheck(false);
    row().w_full().h(sizes::HEIGHT).px(12.0).items_center().radius(sizes::RADIUS_SM).fill(c.field).border(1.0, c.line).child(input.grow(1.0).min_w(0.0))
}

pub fn session_field(app: &Snowkite) -> El {
    field(app, t().session.detail.new_name)
}

pub fn section_field(app: &Snowkite) -> El {
    field(app, t().session.list.section_name)
}
