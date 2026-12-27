//! What an account with a key spent this month, in words, and whether that amount has everything (account-spend.ts).

use super::locale;
use crate::help::format::dollars;
use crate::protocol::AccountInfo;
use crate::words::t;

fn missing(account: &AccountInfo) -> Option<&[String]> {
    account.uncounted.as_deref().filter(|models| !models.is_empty())
}

/// The amount alone, for a row with no room for more: show [`uncounted_mark`] beside it.
pub fn amount_text(account: &AccountInfo) -> String {
    let written = |amount| dollars(locale(), amount, false);
    let budget = account.api.as_ref().map(|api| api.budget).filter(|budget| *budget != 0.0).map(written);
    (t().common.accounts.spent)(&written(account.spent.unwrap_or(0.0)), budget.as_deref())
}

/// A few words when the amount misses some costs.
pub fn uncounted_mark(account: &AccountInfo) -> Option<&'static str> {
    missing(account).map(|_| t().common.accounts.some_uncounted)
}

pub fn spent_text(account: &AccountInfo) -> String {
    let amount = amount_text(account);
    match uncounted_mark(account) {
        Some(mark) => format!("{amount} · {mark}"),
        None => amount,
    }
}

/// Which models that amount misses, for want of a price; none when it has them all.
pub fn uncounted_text(account: &AccountInfo) -> Option<String> {
    missing(account).map(|models| (t().common.accounts.uncounted)(&models.join(", ")))
}
