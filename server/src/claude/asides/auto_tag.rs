//! A tag for a new session, from its first message (Preferences.autoTag): one or two words, asked of Haiku. Checked with
//! 2.1.309: about 4 s and less than a cent per tag, through the user's own Claude Code login.

use std::rc::Rc;
use std::sync::LazyLock;

use fancy_regex::Regex;
use futures_util::future::LocalBoxFuture;
use shared::lists::js;
use shared::lists::tags::{MAX_TAG, fold_tag};
use shared::types::SavedTag;

use crate::base::environment::Environment;
use crate::base::json;
use crate::claude::process::ClaudeBinary;

use super::{ask_haiku, haiku_args, read_haiku_answer};

/// The tag for a first message, its user's rule (empty for none) and saved tags, or None when it has no subject yet or
/// the call failed.
pub type Tagger = Rc<dyn Fn(&str, &str, &[SavedTag]) -> LocalBoxFuture<'static, Option<String>>>;

/// Enough of a long message to tell what it is about.
const MAX_MESSAGE: usize = 2000;
/// Past this many words the model wrote a sentence (« Je n'ai pas assez de contexte… »), not a tag.
const MAX_WORDS: usize = 5;
/// What the model answers for a message without a subject (a greeting).
const NO_TAG: &str = "-";

const SYSTEM_PROMPT: &str = "Give a short tag naming what a request is about, like a label on a folder. Answer only the tag: one word if it \
    can be said in one, two at most, lowercase, no punctuation, in the request's language. Name the thing worked on, not the action: \
    \"refonte du paywall de l’app\" gives \"paywall\", \"fix the login crash on Android\" gives \"login\". If the request has no subject \
    yet (a greeting, \"are you there?\") or you are unsure, answer -. Never answer with a sentence";

pub fn tag_prompt(rule: &str, choices: &[SavedTag]) -> String {
    let listed: Vec<String> = choices
        .iter()
        .map(|choice| {
            let name = json::stringify(&choice.name);
            if choice.hint.is_empty() { name } else { format!("{name} ({})", choice.hint) }
        })
        .collect();
    let mut prompt = SYSTEM_PROMPT.to_owned();
    if !listed.is_empty() {
        prompt += &format!(
            ". The user files their sessions by these tags: {}. When the request belongs to one of them, answer that tag exactly as written, whatever its length",
            listed.join(", ")
        );
    }
    if !rule.is_empty() {
        prompt += &format!(". The user's own rule for their tags follows. When it applies to the request, it wins over the above, capitals included; otherwise ignore it:\n{rule}");
    }
    prompt
}

pub fn build_tag_args(message: &str, rule: &str, choices: &[SavedTag]) -> Vec<String> {
    haiku_args(&tag_prompt(rule, choices), &format!("Request:\n{}", js::head(message, MAX_MESSAGE)), "haiku")
}

/// The words of `text`, its punctuation taken for spaces.
fn plain_words(text: &str) -> Vec<String> {
    static PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"[^\p{{L}}\p{{N}}{}-]", js::SPACES)).expect("a fixed pattern"));
    PUNCTUATION.replace_all(text, " ").split(js::is_space).filter(|word| !word.is_empty() && *word != NO_TAG).map(str::to_owned).collect()
}

/// The tag of `choices` the answer names, whatever its case, accents or quotes.
fn chosen_tag(answer: &str, choices: &[SavedTag]) -> Option<String> {
    let folded = |text: &str| fold_tag(&plain_words(text).join(" "));
    let named = folded(answer);
    (!named.is_empty()).then(|| choices.iter().find(|choice| folded(&choice.name) == named))?.map(|choice| choice.name.clone())
}

/// The model's answer as a tag: two words at most, without quotes or punctuation; None for none. Capitals are kept only
/// under the user's rule (a ticket key, « PROJ-1576 »).
pub fn clean_tag(answer: &str, keep_case: bool) -> Option<String> {
    let words = if keep_case { plain_words(answer) } else { plain_words(&answer.to_lowercase()) };
    if words.len() > MAX_WORDS {
        return None;
    }
    let tag = js::head(&words[..words.len().min(2)].join(" "), MAX_TAG);
    Some(js::trim(&tag).to_owned()).filter(|tag| !tag.is_empty())
}

/// The answer in the output of `claude -p --output-format json`.
pub fn read_tag_output(output: &str, keep_case: bool, choices: &[SavedTag]) -> Option<String> {
    let answer = read_haiku_answer(output)?;
    chosen_tag(&answer, choices).or_else(|| clean_tag(&answer, keep_case))
}

pub fn create_tagger(binary: ClaudeBinary, environment: Environment) -> Tagger {
    Rc::new(move |message, rule, choices| {
        let answer = ask_haiku(&binary, &environment, build_tag_args(message, rule, choices));
        let (keep_case, choices) = (!rule.is_empty(), choices.to_vec());
        Box::pin(async move { read_tag_output(&answer.await?, keep_case, &choices) })
    })
}
