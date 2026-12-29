//! What a name typed on a phone means, and what a wait says with the buttons under it: no state.

use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::{
    accounts::messengers::messenger_name,
    lists::session_names::display_name,
    types::{MessengerKind, PermissionDecision, PermissionPrompt, Question, SessionInfo},
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    base::text,
    claude::stream::diffs::WholeRequest,
    i18n::st,
    messengers::chat::Button,
    sessions::activity::{CONNECT_TOOL_TOOL, KEEP_SIGNED_IN_TOOL, SWITCH_BROWSER_TOOL, USE_MAC_APPS_TOOL, WITH_APPROVAL_TOOL},
};

/// What a button's label is cut to; a question with a longer option lists them all in its text.
pub const MAX_LABEL: usize = 60;
const TICK: &str = "✓ ";

/// The bot's commands, in English like Telegram's own.
pub const COMMANDS: [&str; 10] = ["sessions", "run", "new", "stop", "remote", "follow", "mute", "unfollow", "reset", "help"];

/// One of the bot's commands, or /start.
pub fn is_bot_command(name: &str) -> bool {
    name == "start" || COMMANDS.contains(&name)
}

/// What a wait or a go says and the buttons under it; `raw`: sent as written, as a Markdown link would hide its address.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub text: String,
    pub buttons: Vec<Vec<Button>>,
    pub raw: bool,
}

/// The commands typed with a name after them.
pub const NAMED_COMMANDS: [&str; 7] = ["run", "new", "stop", "remote", "follow", "mute", "unfollow"];

static COMMAND_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(^|[\s?])/({})\b", COMMANDS.join("|"))).expect("a pattern of ours"));

/// A text of ours with its commands as they are typed in the app: `/new` is `/snowkite new` in Slack.
pub fn typed(said: &str, command: &str) -> String {
    if command == "/" { said.to_owned() } else { COMMAND_WORDS.replace_all(said, format!("${{1}}{command}${{2}}")).into_owned() }
}

/// A text of ours that names Telegram, for another app.
pub fn in_app(said: &str, kind: &MessengerKind) -> String {
    said.replace("Telegram", messenger_name(kind))
}

/// `@name` in a text, any case, not inside a longer name (`@Sam` but not `@Samuel` nor `me@sam.dev`).
pub fn mentions(said: &str, name: &str) -> bool {
    let name = text::trim(name);
    if name.is_empty() {
        return false;
    }
    let pattern = format!(r"(?i)(^|[^\p{{L}}\p{{N}}_.@-])@{}(?![\p{{L}}\p{{N}}_-])", fancy_regex::escape(name));
    Regex::new(&pattern).is_ok_and(|pattern| pattern.is_match(said).unwrap_or(false))
}

/// Lowercase without accents, to match what is typed on a phone.
fn plain(typed: &str) -> String {
    let bare: String = typed.nfd().filter(|c| !is_combining_mark(*c)).collect();
    text::trim(&bare.to_lowercase()).to_owned()
}

/// The item whose name `typed` starts with (the longest), and what follows it; else the only one starting with its first
/// word.
pub fn match_by_name<'a, T>(items: &'a [T], name: impl Fn(&T) -> String, typed: &str) -> Option<(&'a T, String)> {
    let wanted = plain(typed);
    let whole = items
        .iter()
        .filter(|item| {
            let known = plain(&name(item));
            !known.is_empty() && (wanted == known || wanted.starts_with(&format!("{known} ")))
        })
        // the first of the longest
        .min_by_key(|item| std::cmp::Reverse(text::len(&name(item))));
    if let Some(item) = whole {
        let after = text::len(text::trim(&name(item))) as i64;
        return Some((item, text::trim(&text::slice(text::trim(typed), after, None)).to_owned()));
    }
    let mut words = text::trim(typed).split(char::is_whitespace).filter(|word| !word.is_empty());
    let first = plain(words.next().unwrap_or_default());
    let mut starting = items.iter().filter(|item| !first.is_empty() && plain(&name(item)).starts_with(&first));
    let item = starting.next()?;
    starting.next().is_none().then(|| (item, words.collect::<Vec<_>>().join(" ")))
}

/// A button cannot hold one of the labels, its tick included: the options are listed in the text, numbered like the
/// buttons.
fn listed(question: &Question) -> bool {
    let tick = if question.multi_select { text::len(TICK) } else { 0 };
    question.options.iter().any(|option| tick + text::len(&option.label) > MAX_LABEL)
}

/// A question's buttons: one per option, ticked when picked if several can be, then a button to send them. `at`: which
/// question of the wait it is.
pub fn question_keyboard(choice: &str, question: &Question, picked: &[String], at: usize) -> Vec<Vec<Button>> {
    let numbered = listed(question);
    let kind = if question.multi_select { "m" } else { "q" };
    let mut rows: Vec<Vec<Button>> = question
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let tick = if question.multi_select && picked.contains(&option.label) { TICK } else { "" };
            let number = if numbered { format!("{}. ", index + 1) } else { String::new() };
            let label = text::slice(&format!("{tick}{number}{}", option.label), 0, Some(MAX_LABEL as i64));
            vec![Button { text: label, callback_data: format!("{kind}:{choice}:{index}:{at}") }]
        })
        .collect();
    if question.multi_select {
        rows.push(vec![Button { text: st().messengers.send.to_owned(), callback_data: format!("v:{choice}::{at}") }]);
    }
    rows
}

/// A question as its message says it: `head`, the options whole when their buttons cannot, and that words answer it too.
pub fn question_text(head: &str, question: &Question) -> String {
    let mut parts = vec![head.to_owned()];
    if listed(question) {
        let options: Vec<String> = question.options.iter().enumerate().map(|(index, option)| format!("{}. {}", index + 1, option.label)).collect();
        parts.push(options.join("\n"));
    }
    parts.push(st().messengers.or_reply.to_owned());
    parts.join("\n\n")
}

/// What a permission asks about, in words where the tool's name says little.
fn tool_words(tool: &str) -> &str {
    let words = &st().messengers;
    match tool {
        SWITCH_BROWSER_TOOL => words.switch_browser,
        KEEP_SIGNED_IN_TOOL => words.keep_signed_in,
        WITH_APPROVAL_TOOL => words.with_approval,
        USE_MAC_APPS_TOOL => words.use_mac_apps,
        CONNECT_TOOL_TOOL => words.connect_tool,
        tool => tool,
    }
}

/// Who waits, with the trigger that started it.
fn who(session: &SessionInfo) -> String {
    let name = display_name(&session.name, session.title.as_deref());
    session.trigger.as_ref().map_or_else(|| name.to_owned(), |trigger| format!("{name} ({})", trigger.name))
}

/// A request for keys where they are given in a form of `fields` lines at most; None when it asks for none.
pub fn keys_by_form(session: &SessionInfo, wait: &PermissionPrompt, choice: &str, fields: usize) -> Option<Draft> {
    let words = &st().messengers;
    let names = wait.secrets.as_ref().filter(|names| !names.is_empty())?;
    let who = who(session);
    if names.len() > fields {
        return Some(Draft { text: (words.keys_in_page)(&who, names), ..Draft::default() });
    }
    let open = Button { text: (words.key_form.open)(names.len()).to_owned(), callback_data: format!("k:{choice}") };
    Some(Draft { text: (words.keys_by_form)(&who, names, &wait.detail), buttons: vec![vec![open]], raw: false })
}

/// What a session waits for, as a message and its buttons (`choice`: the random id the buttons carry). `whole`: a
/// permission with all of its input; `at`: which of its questions it is at.
pub fn wait_message(session: &SessionInfo, wait: &PermissionPrompt, choice: &str, whole: Option<&WholeRequest>, at: usize) -> Draft {
    let words = &st().messengers;
    let who = who(session);
    let plain = |text| Draft { text, ..Draft::default() };
    // no buttons: the values come as a reply to this message; keys of the vault are handed over in the page only
    if let Some(secrets) = &wait.secrets {
        if !secrets.is_empty() {
            return plain((words.keys)(&who, secrets, &wait.detail));
        }
        let stored: Vec<String> = wait.keys.iter().flat_map(|keys| &keys.stored).map(|each| each.name.clone()).collect();
        return plain((words.keys_in_page)(&who, &stored));
    }
    if let Some(question) = wait.questions.as_ref().and_then(|questions| questions.get(at)) {
        return Draft { text: question_text(&(words.question)(&who, &question.question), question), buttons: question_keyboard(choice, question, &[], at), raw: false };
    }
    let (asked, complete) = whole.map_or((wait.detail.as_str(), true), |whole| (whole.text.as_str(), whole.whole));
    let button = |decision: PermissionDecision, text: &str| Button { text: text.to_owned(), callback_data: format!("p:{choice}:{}", decision.as_str()) };
    let deny = button(PermissionDecision::Deny, words.deny);
    // no button approves what is not shown
    let buttons = if complete {
        let mut buttons = vec![button(PermissionDecision::Allow, words.allow), deny];
        if wait.can_always {
            buttons.push(button(PermissionDecision::Always, words.always));
        }
        buttons
    } else {
        vec![deny]
    };
    let detail: Vec<&str> =
        [asked, wait.cause.as_deref().unwrap_or_default(), if complete { "" } else { words.change_not_given }].into_iter().filter(|part| !part.is_empty()).collect();
    Draft { text: (words.permission)(&who, tool_words(&wait.tool), &detail.join("\n\n")), buttons: vec![buttons], raw: true }
}
