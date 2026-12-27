//! The folders sessions may run in (`FoldersPicker` of `src/command/PreferenceFields.tsx`): the suggested ones and those
//! already chosen, checked or not, plus any folder typed in full. Read only when OFFICE_ROOTS sets them.

use rune::{Cursor, El, Key, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{home_relative, without_trailing_separator};
use snowkite_core::protocol::RootSuggestion;
use snowkite_core::rules::paths::is_full_path;
use snowkite_core::words::t;

use super::look::words;
use crate::desktop::files::pick_folder;
use crate::kit::{Button, Field, ring};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What the list shows, and where what is done to it goes: the settings and the first start draw the same one.
pub struct Folders<'a> {
    pub roots: &'a [String],
    /// none while they are looked for
    pub suggestions: Option<&'a [RootSuggestion]>,
    pub locked: bool,
    pub other: &'a TextEdit,
    pub other_of: fn(&mut Snowkite) -> &mut TextEdit,
    pub change: Change,
}

/// Changes the folders chosen.
pub type Change = fn(&mut Snowkite, &mut Tx, &mut dyn FnMut(&mut Vec<String>));

fn add(app: &mut Snowkite, tx: &mut Tx, folder: &str, change: Change) {
    change(app, tx, &mut |roots| {
        if !roots.iter().any(|root| root == folder) {
            roots.push(folder.to_owned());
        }
    });
}

fn add_typed(app: &mut Snowkite, tx: &mut Tx, other_of: fn(&mut Snowkite) -> &mut TextEdit, change: Change) {
    let typed = other_of(app).text.trim().to_owned();
    let folder = without_trailing_separator(&typed);
    if is_full_path(folder) {
        add(app, tx, folder, change);
        other_of(app).clear();
    }
}

/// A box to check, with nothing in it but its mark.
fn check(checked: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let tile = row().size(14.0, 14.0).items_center().justify_center().radius(sizes::RADIUS_XS);
    if checked { tile.fill(c.accent).child(icons::sized(icons::check(), 10.0).color(c.accent_text)) } else { tile.fill(c.field).border(1.0, c.tint_4) }
}

impl Folders<'_> {
    pub fn build(self, picked: fn(&mut Snowkite, &std::path::Path, &mut Tx), theme: &Theme) -> El {
        let (c, said) = (&theme.colors, &t().settings.folders);
        if self.locked {
            let list = (said.locked_list)(&self.roots.iter().map(|root| home_relative(root)).collect::<Vec<_>>().join(", "));
            return words(&[(said.locked_by, false), ("OFFICE_ROOTS", true), (&list, false)], sizes::BODY, theme).key("folders-locked").color(c.text);
        }
        let change = self.change;
        let suggested = self.suggestions.unwrap_or_default();
        let others = self.roots.iter().filter(|root| !suggested.iter().any(|one| one.path == **root));
        let listed = suggested.iter().map(|one| (one.path.clone(), Some(one.projects))).chain(others.map(|root| (root.clone(), None)));
        let mut list = col().key("folders").w_full().role("list");
        for (at, (folder, projects)) in listed.enumerate() {
            let checked = self.roots.contains(&folder);
            let count = match projects {
                None => said.added.to_owned(),
                Some(count) if count < 0 => said.not_looked_into.to_owned(),
                Some(count) => (said.projects)(count as f64),
            };
            let name = home_relative(&folder);
            let body = row().key(format!("folder-{folder}")).w_full().py(8.0).gap(8.0).items_center().cursor(Cursor::Pointer).child(check(checked, theme));
            let body = body.child(text(name.clone()).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden());
            let body = body.child(text(count.clone()).font(sizes::BODY).color(c.text_muted).a11y_hidden()).help(folder.clone());
            let toggled = folder.clone();
            let toggle = move |app: &mut Snowkite, tx: &mut Tx| {
                change(app, tx, &mut |roots| match roots.iter().position(|root| *root == toggled) {
                    Some(at) => drop(roots.remove(at)),
                    None => roots.push(toggled.clone()),
                });
            };
            if at > 0 {
                list = list.child(el().w_full().h(1.0).fill(c.border));
            }
            list = list.child(headless::Checkbox::new(checked, ring(body, theme)).label(format!("{name}, {count}")).on_toggle_tx(toggle).build());
        }
        if self.suggestions.is_none() {
            list = list.child(text(said.searching).font(sizes::BODY).color(c.text_muted));
        }
        let other_of = self.other_of;
        let field = Field::new("folder-other", said.other_label, self.other).placeholder(said.other_placeholder).on_edit(other_of);
        let field = field.on_submit(move |app: &mut Snowkite, tx: &mut Tx| add_typed(app, tx, other_of, change)).on_key(|_: &mut Snowkite, event, tx| {
            let leaves = event.key == Key::Escape;
            if leaves {
                tx.blur();
            }
            leaves
        });
        let browse = Button::new("folder-browse", said.browse).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick_folder(app, tx, picked));
        let full = is_full_path(self.other.text.trim());
        let button = Button::new("folder-add", said.add).disabled(!full).on_press(move |app: &mut Snowkite, tx: &mut Tx| add_typed(app, tx, other_of, change));
        let foot = row().w_full().pt(8.0).gap(8.0).items_center().child(col().grow(1.0).min_w(0.0).child(field.build(theme))).child(browse.build(theme)).child(button.build(theme));
        col().w_full().child(list).child(foot)
    }
}
