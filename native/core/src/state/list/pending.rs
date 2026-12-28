//! What git says of a session's folder (files not committed, commits not pushed), in the words of src/state/pending.ts.

use crate::protocol::GitPending;
use crate::words::t;

pub fn git_summary(git: &GitPending) -> Option<String> {
    let words = &t().session.pending;
    let dirty = (git.dirty > 0).then(|| (words.dirty)(git.dirty as f64));
    let unpushed = (git.unpushed > 0).then(|| if git.no_upstream { words.never_pushed.to_owned() } else { (words.unpushed)(git.unpushed as f64) });
    let parts: Vec<String> = [dirty, unpushed].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}
