//! What is asked before something goes for good: one small window for the whole app, over whatever is open, a dialog
//! included. What it closes on gets the keyboard back.

use std::rc::Rc;

use rune::{Cx, El, Tx, text};
use snowkite_core::words::t;

use crate::kit::{Button, Dialog, Tone, icon_button};
use crate::screens::menus::{Action, Item};
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

/// The question, what goes with it, and the button that does it.
#[derive(Clone)]
pub struct Ask {
    title: String,
    said: Option<String>,
    yes: String,
    tone: Tone,
}

impl Ask {
    pub fn new(title: impl Into<String>, yes: impl Into<String>) -> Self {
        Self { title: title.into(), said: None, yes: yes.into(), tone: Tone::Destroy }
    }

    pub fn said(mut self, said: impl Into<String>) -> Self {
        self.said = Some(said.into());
        self
    }

    /// Nothing is lost by it: its button is not red.
    pub fn harmless(mut self) -> Self {
        self.tone = Tone::Primary;
        self
    }
}

struct Asked {
    ask: Ask,
    act: Action,
    window: Option<String>,
}

#[derive(Default)]
pub struct Sure {
    asked: Option<Asked>,
}

/// Whether it asks in this window.
pub fn is_open(app: &Snowkite, window: Option<&str>) -> bool {
    app.sure.asked.as_ref().is_some_and(|asked| asked.window.as_deref() == window)
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.sure.asked = None;
}

impl Place for Sure {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let Asked { ask, act, .. } = app.sure.asked.as_ref().filter(|asked| asked.window.as_deref() == cx.window_key())?;
        let theme = &app.look.theme;
        let act = act.clone();
        let no = Button::new("sure-no", t().common.sure.cancel).on_press(close).build(theme);
        let yes = Button::new("sure-yes", ask.yes.clone()).tone(ask.tone).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            close(app, tx);
            act(app, tx);
        });
        let said = ask.said.as_ref().map(|said| text(said.clone()).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full());
        let dialog = said.into_iter().fold(Dialog::new("sure", &ask.title).question(), Dialog::child);
        Some(dialog.actions([no, yes.build(theme).autofocus()]).on_close(close).build(theme, cx.window_size()))
    }
}

pub fn ask(app: &mut Snowkite, ask: Ask, act: impl Fn(&mut Snowkite, &mut Tx) + 'static, tx: &mut Tx) {
    // over a dialog, which would keep the keyboard
    tx.focus_when_shown("sure-yes", tx.focus_visible());
    app.sure.asked = Some(Asked { ask, act: Rc::new(act), window: tx.window_key().map(str::to_owned) });
}

fn asks(ask: Ask, act: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let act = Rc::new(act);
    move |app: &mut Snowkite, tx: &mut Tx| {
        let act = act.clone();
        self::ask(app, ask.clone(), move |app, tx| act(app, tx), tx);
    }
}

/// `button`, which asks before it acts.
pub fn button(button: Button, ask: Ask, act: impl Fn(&mut Snowkite, &mut Tx) + 'static, theme: &Theme) -> El {
    button.on_press(asks(ask, act)).build(theme).shrink_by(0.0)
}

/// The bin of what `name` says.
pub fn bin(key: impl Into<String>, name: &str, ask: Ask, act: impl Fn(&mut Snowkite, &mut Tx) + 'static, theme: &Theme) -> El {
    button(icon_button(key, name, icons::remove()).tone(Tone::Danger), ask, act, theme)
}

/// The same as a row of a menu.
pub fn row(key: &str, name: &str, ask: Ask, act: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> Item {
    Item::new(name).key(key).icon(icons::remove()).danger(true).on_select(asks(ask, act))
}
