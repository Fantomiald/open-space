//! A rule as a sentence: "If the branch contains PROJ- → Acme + section Work".

use rune::{El, TextStyle, row, text};
use snowkite_core::protocol::{RuleAction, RuleActionKind, RuleCondition, RulePrState, SavedTag};
use snowkite_core::words::t;

use super::relative;
use crate::icons;
use crate::screens::shared::marks::tag_chip;
use crate::theme::{Theme, sizes, tags};

/// The height of what stands out in a sentence.
const HEIGHT: f32 = 22.0;

enum Piece {
    /// what links the rest
    Word(String),
    Plain(String),
    Value(String),
    Tag(String),
    Section(String),
}

fn condition(condition: &RuleCondition, pieces: &mut Vec<Piece>) {
    use Piece::{Plain, Value, Word};
    let words = &t().settings.rules.sentence;
    let word = |word: &str| Word(word.to_owned());
    let unsaid = || Value("…".to_owned());
    match condition {
        RuleCondition::Text { text, fields } => {
            let mut fields: Vec<&str> = fields.iter().filter_map(|field| words.fields.get(field.as_str())).collect();
            let last = fields.pop().unwrap_or(words.nothing);
            pieces.push(Plain(if fields.is_empty() { last.to_owned() } else { format!("{} {} {last}", fields.join(", "), words.or) }));
            pieces.push(word(words.contains));
            pieces.push(if text.is_empty() { unsaid() } else { Value(text.clone()) });
        }
        RuleCondition::Repo { repos } => {
            pieces.push(word(words.repo_is));
            for (at, repo) in repos.iter().enumerate() {
                if at > 0 {
                    pieces.push(word(words.or));
                }
                pieces.push(Value(relative(repo)));
            }
            if repos.is_empty() {
                pieces.push(unsaid());
            }
        }
        RuleCondition::Pr { state: RulePrState::None, .. } => pieces.push(word(words.no_pr)),
        RuleCondition::Pr { state, target } => {
            pieces.push(word(words.pr));
            pieces.push(Plain(words.pr_states.get(state.as_str()).unwrap_or_default().to_owned()));
            if *state != RulePrState::Shipped && target.as_str() != "any" {
                pieces.push(word(words.to));
                let name = if target.as_str().is_empty() { "…" } else { t().settings.rules.pr_targets.get(target.as_str()).unwrap_or(target.as_str()) };
                pieces.push(Plain(name.to_owned()));
            }
        }
        RuleCondition::Run { state } => {
            pieces.push(word(words.run_is));
            pieces.push(Plain(words.run_states.get(state.as_str()).unwrap_or_default().to_owned()));
        }
        RuleCondition::Other => pieces.push(unsaid()),
    }
}

fn pieces(when: &[RuleCondition], actions: &[RuleAction]) -> Vec<Piece> {
    let words = &t().settings.rules.sentence;
    let mut pieces = vec![Piece::Word(words.r#if.to_owned())];
    for (at, one) in when.iter().enumerate() {
        if at > 0 {
            pieces.push(Piece::Word(words.and.to_owned()));
        }
        condition(one, &mut pieces);
    }
    pieces.push(Piece::Word("→".to_owned()));
    for (at, action) in actions.iter().enumerate() {
        if at > 0 {
            pieces.push(Piece::Word("+".to_owned()));
        }
        let value = action.value.clone();
        if value.is_empty() {
            pieces.push(Piece::Value("…".to_owned()));
        } else if action.kind == RuleActionKind::Section {
            pieces.push(Piece::Word(words.section.to_owned()));
            pieces.push(Piece::Section(value));
        } else {
            if action.kind == RuleActionKind::Remove {
                pieces.push(Piece::Word(words.removes.to_owned()));
            }
            pieces.push(Piece::Tag(value));
        }
    }
    pieces
}

pub fn tag(key: &str, name: &str, saved: &[SavedTag], theme: &Theme) -> El {
    tag_chip(key, name, tags::hue(name, saved), theme).h(HEIGHT)
}

pub fn section(name: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let icon = icons::sized(icons::inbox(), sizes::ICON_XS).color(c.text_muted);
    let name = text(name.to_owned()).font(sizes::LABEL).color(c.text).truncate().shrink().min_w(0.0);
    row().h(HEIGHT).px(8.0).gap(5.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_2).max_w_full().child(icon).child(name)
}

/// The sentence drawn, and as it is read.
pub fn sentence(when: &[RuleCondition], actions: &[RuleAction], saved: &[SavedTag], theme: &Theme) -> (El, String) {
    let c = &theme.colors;
    let mut line = row().w_full().min_w(0.0).flex_wrap().gap(6.0).items_center();
    let mut said = vec![];
    for (at, piece) in pieces(when, actions).into_iter().enumerate() {
        let plain = |words: &str, ink| text(words.to_owned()).font(sizes::BODY).color(ink).wrap().shrink();
        let (drawn, words) = match piece {
            Piece::Word(words) if words == "→" => (plain(&words, c.text_muted).px(2.0), words),
            Piece::Word(words) => (plain(&words, c.text_muted), words),
            Piece::Plain(words) => (plain(&words, c.text), words),
            Piece::Value(words) => {
                let value = text(words.clone()).font(TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).mono()).color(c.text).truncate().shrink().min_w(0.0);
                (row().h(HEIGHT).px(7.0).items_center().radius(sizes::RADIUS_SM).fill(c.shade_2).border(1.0, c.tint_2).max_w_full().child(value), words)
            }
            Piece::Tag(name) => (tag(&format!("piece-{at}"), &name, saved, theme).max_w_full(), name),
            Piece::Section(name) => (section(&name, theme), name),
        };
        line = line.child(drawn);
        if words != "→" {
            said.push(words);
        } else {
            said.push(",".to_owned());
        }
    }
    (line, said.join(" ").replace(" ,", ","))
}
