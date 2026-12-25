//! How many tests a command says passed and failed, from the summary of the usual runners.

use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::types::{Num, TestCount};

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a valid pattern")
}

/// the colors a terminal program writes
static COLORS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\x1b\[[0-9;]*m"));
/// node, Jest, Vitest, Pest, cargo, pytest, Mocha and Playwright
static SUMMARIES: LazyLock<[Regex; 5]> = LazyLock::new(|| {
    [
        pattern(r"(?m)^\s*Tests:?\s+.*\b(?:passed|failed)\b.*$"),
        pattern(r"(?m)^test result: .*$"),
        pattern(r"(?m)^=+ .*\b(?:passed|failed)\b.* =+\s*$"),
        pattern(r"(?m)^\s*\d+ (?:passed \([\d.]+m?s\)|failed|passing \(.*\)|failing)\s*$"),
        pattern(r"(?m)^(?:#|ℹ) (?:pass|fail) \d+\s*$"),
    ]
});

fn total(text: &str, of: &Regex) -> f64 {
    of.captures_iter(text).flatten().filter_map(|found| found.get(1)?.as_str().parse::<f64>().ok()).sum()
}

fn count(passed: f64, failed: f64) -> TestCount {
    TestCount { passed: Num(passed), failed: Num(failed) }
}

/// From the summary of the usual runners (PHPUnit's too); None when the output has none.
pub fn test_count(output: &str) -> Option<TestCount> {
    static PASSED: LazyLock<[Regex; 2]> = LazyLock::new(|| [pattern(r"(\d+) pass(?:ed|ing)\b"), pattern(r"(?:#|ℹ) pass (\d+)")]);
    static FAILED: LazyLock<[Regex; 2]> = LazyLock::new(|| [pattern(r"(\d+) fail(?:ed|ing)\b"), pattern(r"(?:#|ℹ) fail (\d+)")]);
    static ALL_GOOD: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^OK \((\d+) tests?, \d+ assertions?\)"));
    static SOME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^Tests: (\d+), Assertions: \d+(.*)$"));
    static WRONG: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?:Failures|Errors): (\d+)"));
    let text = COLORS.replace_all(output, "").into_owned();
    let text = text.as_str();
    let summaries: Vec<&str> = SUMMARIES.iter().flat_map(|summary| summary.find_iter(text).flatten().map(|found| found.as_str())).collect();
    if !summaries.is_empty() {
        let summaries = summaries.join("\n");
        let sum = |all: &[Regex; 2]| all.iter().map(|each| total(&summaries, each)).sum::<f64>();
        let (passed, failed) = (sum(&PASSED), sum(&FAILED));
        return (passed + failed > 0.0).then(|| count(passed, failed));
    }
    if ALL_GOOD.is_match(text).unwrap_or(false) {
        return Some(count(total(text, &ALL_GOOD), 0.0));
    }
    let some = SOME.captures(text).ok()??;
    let failed = total(some.get(2)?.as_str(), &WRONG);
    Some(count(some.get(1)?.as_str().parse::<f64>().ok()? - failed, failed))
}

#[cfg(test)]
mod tests;
