//! A notification for the app, written under the screen where it shows: a title and a text, or the whole of its JSON.
//! `NotificationForm` of `src/command/SimulatorSettings.tsx`.

use rune::{El, TextEdit, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::SimulatorSettingsAction;
use snowkite_core::rules::simulator::session_of_simulator;
use snowkite_core::rules::simulator_settings::push_payload;
use snowkite_core::words::t;

use super::{act, target};
use crate::kit::frames::line;
use crate::kit::{Button, Field, Tone, icon_button};
use crate::screens::simulator::eyes::Sheet;
use crate::screens::simulator::view;
use crate::theme::sizes;
use crate::{Snowkite, icons};

#[derive(Default)]
pub(super) struct Form {
    title: TextEdit,
    body: TextEdit,
    /// the whole of it, once asked for
    json: Option<TextEdit>,
    refused: bool,
}

impl Form {
    fn payload(&self) -> String {
        self.json.as_ref().map_or_else(|| payload_of(&self.title.text, &self.body.text), |json| json.text.clone())
    }

    fn blank(&self) -> bool {
        self.json.is_none() && self.title.text.trim().is_empty() && self.body.text.trim().is_empty()
    }
}

/// In the order the page writes it.
fn payload_of(title: &str, body: &str) -> String {
    let quoted = |words: &str| serde_json::Value::from(words).to_string();
    format!("{{\n  \"aps\": {{\n    \"alert\": {{\n      \"title\": {},\n      \"body\": {}\n    }},\n    \"sound\": \"default\"\n  }}\n}}", quoted(title), quoted(body))
}

const TITLE: &str = "simulator-notify-title";
const PAYLOAD: &str = "simulator-notify-payload";

/// Shows the screen of the device `id` again, the notification to write under it.
pub(super) fn write(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let session = session_of_simulator(id).to_owned();
    view::show_settings(app, id, false, tx);
    let form = app.simulator_settings.forms.entry(session.clone()).or_default();
    tx.focus_when_shown(if form.json.is_some() { PAYLOAD } else { TITLE }, tx.by_keys());
    app.simulator_eyes.sheets.insert(session, Sheet::Notification);
}

fn close(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let session = session_of_simulator(id);
    app.simulator_eyes.sheets.remove(session);
    app.simulator_settings.forms.remove(session);
    // the keyboard goes to the button of the settings
    view::show_settings(app, id, false, tx);
}

fn send(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(bundle_id) = target(app, id).1.map(str::to_owned) else { return };
    let Some(form) = app.simulator_settings.forms.get_mut(session_of_simulator(id)).filter(|form| !form.blank()) else { return };
    let payload = form.payload();
    form.refused = !push_payload(&payload);
    if !form.refused {
        act(app, id, SimulatorSettingsAction::Notify { bundle_id, payload: payload.into() }, tx);
    }
}

fn turn(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(form) = app.simulator_settings.forms.get_mut(session_of_simulator(id)) else { return };
    form.refused = false;
    form.json = if form.json.is_some() {
        None
    } else {
        let mut json = TextEdit::default();
        json.replace_text(form.payload());
        Some(json)
    };
    tx.focus_when_shown(if form.json.is_some() { PAYLOAD } else { TITLE }, tx.by_keys());
}

pub(super) fn form(app: &Snowkite, id: &str) -> Option<El> {
    let session = session_of_simulator(id);
    let form = app.simulator_settings.forms.get(session).filter(|_| app.simulator_eyes.sheets.get(session) == Some(&Sheet::Notification))?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let c = &theme.colors;
    let (name, bundle) = target(app, id);
    let title = (words.notify_title)(name);
    let sends = || {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| send(app, &id, tx)
    };
    let field = |key: &str, label: &str, edit: &TextEdit, of: fn(&mut Form) -> &mut TextEdit, dress: fn(Field) -> Field| {
        let (typed, changed) = (session.to_owned(), session.to_owned());
        let field = dress(Field::new(key, label, edit).tall())
            .on_edit(move |app: &mut Snowkite| of(app.simulator_settings.forms.entry(typed.clone()).or_default()))
            .on_change(move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(form) = app.simulator_settings.forms.get_mut(&changed) {
                    form.refused = false;
                }
            })
            .on_submit(sends());
        (text(label.to_owned()).font(sizes::SMALL).color(c.text_muted).a11y_hidden(), field)
    };
    let laid = |(label, field): (El, Field)| col().w_full().gap(6.0).child(label).child(field.build(theme));
    let fields = match &form.json {
        None => vec![
            laid(field(TITLE, words.subject, &form.title, |form| &mut form.title, |field| field)),
            laid(field("simulator-notify-body", words.body, &form.body, |form| &mut form.body, |field| field)),
        ],
        Some(json) => {
            let (label, field) = field(PAYLOAD, words.payload, json, |form| form.json.get_or_insert_default(), |field| field.code().rows(6, 10));
            vec![laid((label, field.error(form.refused.then_some(words.payload_wrong))))]
        }
    };
    // too long, though it was not written as JSON
    let wrong = (form.refused && form.json.is_none()).then(|| text(words.payload_wrong).font(sizes::SMALL).color(c.error).wrap().role("alert"));
    let of = id.to_owned();
    let cross = icon_button("simulator-notify-close", words.close, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, &of, tx));
    let said = text(title.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::SEMIBOLD)).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
    let head = row().w_full().items_center().child(said).child(cross.build(theme));
    let send = Button::new("simulator-notify-send", words.send).icon(icons::bell(false)).tone(Tone::Primary).disabled(bundle.is_none() || form.blank()).on_press(sends());
    let of = id.to_owned();
    let json = Button::new("simulator-notify-json", if form.json.is_some() { words.plain } else { words.json });
    let json = json.on_press(move |app: &mut Snowkite, tx: &mut Tx| turn(app, &of, tx));
    let foot = row().w_full().flex_wrap().gap(8.0).child(send.build(theme)).child(json.build(theme));
    let body = col().w_full().px(12.0).pt(8.0).pb(12.0).gap(12.0).child(head).children(fields).children(wrong).child(foot);
    Some(col().key("simulator-notify").w_full().shrink_by(0.0).role("group").label(title).child(line(theme)).child(body))
}
