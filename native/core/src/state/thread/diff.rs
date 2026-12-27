//! The diff of what a session changed, and the comments left on its lines: the logic of `src/state/diff.ts`,
//! `edit-diff.ts` and `line-comments.ts`, with the messages that carry it.

use std::collections::BTreeMap;

use serde::Deserialize;

/// What became of a file, as git says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Modified,
    Added,
    Deleted,
    /// not in a git repository: there is no diff
    Outside,
}

/// A file the session wrote, as the server says it (`FileChange`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: Status,
    pub added: u64,
    pub removed: u64,
    /// its unified diff, from the first hunk on
    pub patch: String,
    #[serde(default)]
    pub binary: bool,
    /// the patch was too long to be sent whole
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Changes {
    pub files: Vec<FileChange>,
    pub added: u64,
    pub removed: u64,
    /// all the files the session wrote, those with nothing left to show included
    pub touched: u64,
}

/// The session and its changes, when `message` is the server's answer to `{"t":"changes"}`.
pub fn changes_message(message: &str) -> Option<(String, Changes)> {
    #[derive(Deserialize)]
    struct Answer {
        t: String,
        #[serde(rename = "sessionId")]
        session: String,
        changes: Changes,
    }
    let answer: Answer = serde_json::from_str(message).ok()?;
    (answer.t == "changes").then_some((answer.session, answer.changes))
}

/// What a line of a diff is; `Hunk`: where a run of lines starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Hunk,
    Context,
    Add,
    Remove,
}

/// A line of a file's diff, with its numbers before and after; a hunk has both, and its section as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: Kind,
    pub before: Option<u32>,
    pub after: Option<u32>,
    pub text: String,
}

/// `@@ -1,3 +1,4 @@ section`: the two first lines and the section.
fn hunk_header(line: &str) -> Option<(u32, u32, &str)> {
    fn range(text: &str, sign: char) -> Option<(u32, &str)> {
        let text = text.strip_prefix(sign)?;
        let (range, rest) = text.split_once(' ')?;
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        count.parse::<u32>().ok()?;
        Some((start.parse().ok()?, rest))
    }
    let (before, rest) = range(line.strip_prefix("@@ ")?, '-')?;
    let (after, rest) = range(rest, '+')?;
    let section = rest.strip_prefix("@@")?;
    Some((before, after, section.strip_prefix(' ').unwrap_or(section)))
}

/// The rows of a unified diff from its first hunk on.
pub fn rows(patch: &str) -> Vec<DiffRow> {
    let (mut before, mut after) = (0u32, 0u32);
    let mut rows = Vec::new();
    // the number of a line, which the next one of its side follows
    let next = |number: &mut u32| {
        let this = *number;
        *number = number.saturating_add(1);
        Some(this)
    };
    for line in patch.split('\n') {
        let row = |kind, before, after, text: &str| DiffRow { kind, before, after, text: text.to_owned() };
        if let Some((old, new, section)) = hunk_header(line) {
            (before, after) = (old, new);
            rows.push(row(Kind::Hunk, Some(old), Some(new), section));
        } else if let Some(text) = line.strip_prefix('+') {
            rows.push(row(Kind::Add, None, next(&mut after), text));
        } else if let Some(text) = line.strip_prefix('-') {
            rows.push(row(Kind::Remove, next(&mut before), None, text));
        } else if let Some(text) = line.strip_prefix(' ') {
            rows.push(row(Kind::Context, next(&mut before), next(&mut after), text));
        }
        // "\ No newline at end of file" and the empty end say nothing worth a row
    }
    rows
}

/// A part of an edit's diff, as Claude Code gives it (`DiffHunk`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<String>,
}

/// One line of an edit as the conversation shows it, with its one number; `Hunk`: the gap between two hunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditRow {
    pub kind: Kind,
    pub number: Option<u32>,
    pub text: String,
}

/// The rows of an edit's hunks, numbered as Claude Code numbers them: a removed line by the file before, the others
/// by the file after; a gap before every hunk but the first.
pub fn edit_rows(hunks: &[DiffHunk]) -> Vec<EditRow> {
    let patch: Vec<String> = hunks.iter().map(|hunk| format!("@@ -{} +{} @@\n{}", hunk.old_start, hunk.new_start, hunk.lines.join("\n"))).collect();
    rows(&patch.join("\n"))
        .into_iter()
        .enumerate()
        .filter_map(|(index, row)| match row.kind {
            Kind::Hunk => (index > 0).then(|| EditRow { kind: Kind::Hunk, number: None, text: String::new() }),
            kind => Some(EditRow { kind, number: if kind == Kind::Remove { row.before } else { row.after }, text: row.text }),
        })
        .collect()
}

/// Which side of the diff a line is counted on: the file before (a removed line) or after (an added or kept one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineSide {
    Old,
    New,
}

/// A pending comment: the file as the session wrote it, the line on its side, what that line says, and the comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineComment {
    pub path: String,
    pub side: LineSide,
    pub line: u32,
    pub code: String,
    pub text: String,
}

/// One key per commented line of a file.
pub fn line_key(path: &str, side: LineSide, line: u32) -> String {
    let side = match side {
        LineSide::Old => "old",
        LineSide::New => "new",
    };
    format!("{side}:{line}:{path}")
}

impl LineComment {
    pub fn key(&self) -> String {
        line_key(&self.path, self.side, self.line)
    }
}

/// The line a row of a diff stands for: a removed line by its old number, any other by its new one; none for a hunk.
pub fn row_target(row: &DiffRow) -> Option<(LineSide, u32)> {
    match row.kind {
        Kind::Hunk => None,
        Kind::Remove => row.before.map(|line| (LineSide::Old, line)),
        Kind::Context | Kind::Add => row.after.map(|line| (LineSide::New, line)),
    }
}

/// The comments with this one put in: in place of the one on the same line, gone when its text is empty.
pub fn put_comment(comments: &[LineComment], comment: LineComment) -> Vec<LineComment> {
    let key = comment.key();
    let at = comments.iter().position(|other| other.key() == key);
    let mut next = drop_comment(comments, &key);
    if !comment.text.trim().is_empty() {
        next.insert(at.unwrap_or(next.len()), comment);
    }
    next
}

pub fn drop_comment(comments: &[LineComment], key: &str) -> Vec<LineComment> {
    comments.iter().filter(|comment| comment.key() != key).cloned().collect()
}

/// The comments in reading order: by file, then by line.
pub fn sorted_comments(comments: &[LineComment]) -> Vec<LineComment> {
    let mut sorted = comments.to_vec();
    sorted.sort_by_cached_key(|comment| (comment.path.to_lowercase(), comment.path.clone(), comment.line, comment.side != LineSide::Old));
    sorted
}

/// A path from the session's folder when it is inside it, as written otherwise.
pub fn session_path(file: &str, cwd: &str) -> String {
    let file = file.replace('\\', "/");
    let base = cwd.replace('\\', "/");
    let base = base.strip_suffix('/').unwrap_or(&base);
    match file.strip_prefix(base).and_then(|rest| rest.strip_prefix('/')) {
        Some(inside) => inside.to_owned(),
        None => file,
    }
}

/// The words of the message the comments leave in.
pub struct ReviewWords {
    pub intro: fn(usize) -> String,
    pub removed_line: &'static str,
}

/// The one message the comments leave in: a short introduction, then each comment under its `path:line`, the line it
/// is about quoted, the files and lines in reading order.
pub fn compose_review(comments: &[LineComment], cwd: &str, words: &ReviewWords) -> String {
    let items = sorted_comments(comments).into_iter().enumerate().map(|(index, comment)| {
        let removed = if comment.side == LineSide::Old { format!(" ({})", words.removed_line) } else { String::new() };
        let mut item = format!("{}. {}:{}{removed}", index + 1, session_path(&comment.path, cwd), comment.line);
        if !comment.code.trim().is_empty() {
            item.push_str(&format!("\n   > {}", comment.code.trim()));
        }
        for line in comment.text.trim().split('\n') {
            item.push_str(format!("\n   {line}").trim_end_matches([' ', '\t', '\r']));
        }
        item
    });
    std::iter::once((words.intro)(comments.len())).chain(items).collect::<Vec<_>>().join("\n\n")
}

/// The pending comments of each session, and what is being typed and not kept yet (in one field at a time). In memory:
/// whoever owns it writes it down.
#[derive(Debug, Default)]
pub struct Comments {
    by_session: BTreeMap<String, Vec<LineComment>>,
    draft: Option<(String, LineComment)>,
}

impl Comments {
    pub fn of(&self, session: &str) -> &[LineComment] {
        self.by_session.get(session).map_or(&[], Vec::as_slice)
    }

    /// The sessions with a comment waiting.
    pub fn sessions(&self) -> impl Iterator<Item = &str> {
        self.by_session.keys().map(String::as_str)
    }

    pub fn draft(&self) -> Option<&(String, LineComment)> {
        self.draft.as_ref()
    }

    pub fn type_in(&mut self, session: &str, comment: LineComment) {
        self.draft = Some((session.to_owned(), comment));
    }

    /// Keeps what was being typed as a pending comment (its field closes: another line opened, the diff changed); an
    /// empty text changes nothing.
    pub fn keep_draft(&mut self) {
        if let Some((session, comment)) = self.draft.take()
            && !comment.text.trim().is_empty()
        {
            self.put(&session, comment);
        }
    }

    pub fn drop_draft(&mut self) {
        self.draft = None;
    }

    pub fn put(&mut self, session: &str, comment: LineComment) {
        let next = put_comment(self.of(session), comment);
        self.set(session, next);
    }

    pub fn remove(&mut self, session: &str, key: &str) {
        let next = drop_comment(self.of(session), key);
        self.set(session, next);
    }

    pub fn clear(&mut self, session: &str) {
        self.set(session, Vec::new());
    }

    /// Only the comments of the sessions still there.
    pub fn keep(&mut self, sessions: &[&str]) {
        self.by_session.retain(|session, _| sessions.contains(&session.as_str()));
    }

    fn set(&mut self, session: &str, comments: Vec<LineComment>) {
        if comments.is_empty() {
            self.by_session.remove(session);
        } else {
            self.by_session.insert(session.to_owned(), comments);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: Kind, before: impl Into<Option<u32>>, after: impl Into<Option<u32>>, text: &str) -> DiffRow {
        DiffRow { kind, before: before.into(), after: after.into(), text: text.into() }
    }

    // src/state/logic.test.ts, "a file's diff"
    /// numbers the lines kept, added and removed, hunk by hunk
    #[test]
    fn numbers_the_lines_kept_added_and_removed_hunk_by_hunk() {
        assert_eq!(
            rows("@@ -3,2 +3,3 @@ function main\n keep\n-old\n+new\n+more\n\\ No newline at end of file\n@@ -10 +11 @@\n-x\n"),
            [
                row(Kind::Hunk, 3, 3, "function main"),
                row(Kind::Context, 3, 3, "keep"),
                row(Kind::Remove, 4, None, "old"),
                row(Kind::Add, None, 4, "new"),
                row(Kind::Add, None, 5, "more"),
                row(Kind::Hunk, 10, 11, ""),
                row(Kind::Remove, 10, None, "x"),
            ]
        );
        assert!(rows("").is_empty());
    }

    fn hunk(old_start: u32, new_start: u32, lines: &[&str]) -> DiffHunk {
        DiffHunk { old_start, new_start, lines: lines.iter().map(|line| (*line).to_owned()).collect() }
    }

    fn edit_row(kind: Kind, number: impl Into<Option<u32>>, text: &str) -> EditRow {
        EditRow { kind, number: number.into(), text: text.into() }
    }

    // src/state/edit-diff.test.ts
    /// numbers each line as Claude Code does: the old number for a removed one, the new one otherwise, a gap between hunks
    #[test]
    fn numbers_each_line_as_claude_code_does_with_a_gap_between_hunks() {
        let hunks =
            [hunk(2, 2, &["   let sum = 0;", "-  sum += item.price;", "+  sum += item.price * item.quantity;", "   return sum;"]), hunk(40, 40, &[" export const VAT = 0.2;"])];
        assert_eq!(
            edit_rows(&hunks),
            [
                edit_row(Kind::Context, 2, "  let sum = 0;"),
                edit_row(Kind::Remove, 3, "  sum += item.price;"),
                edit_row(Kind::Add, 3, "  sum += item.price * item.quantity;"),
                edit_row(Kind::Context, 4, "  return sum;"),
                edit_row(Kind::Hunk, None, ""),
                edit_row(Kind::Context, 40, "export const VAT = 0.2;"),
            ]
        );
    }

    /// numbers a created file from its first line
    #[test]
    fn numbers_a_created_file_from_its_first_line() {
        assert_eq!(edit_rows(&[hunk(0, 1, &["+# Notes", "+"])]), [edit_row(Kind::Add, 1, "# Notes"), edit_row(Kind::Add, 2, "")]);
    }

    fn comment(path: &str, line: u32, text: &str) -> LineComment {
        LineComment { path: path.into(), side: LineSide::New, line, code: String::new(), text: text.into() }
    }

    fn old(path: &str, line: u32, text: &str) -> LineComment {
        LineComment { side: LineSide::Old, ..comment(path, line, text) }
    }

    fn texts(comments: &[LineComment]) -> Vec<&str> {
        comments.iter().map(|comment| comment.text.as_str()).collect()
    }

    // src/state/line-comments.test.ts
    /// a removed line is counted on the old side, an added or kept one on the new side, a hunk on none
    #[test]
    fn a_removed_line_is_counted_on_the_old_side_another_on_the_new_one_a_hunk_on_none() {
        let rows = rows("@@ -86,3 +86,4 @@ export\n   if (seen) return;\n-  await handlePayment(event);\n+  await db.insert(event.id);\n+  await handlePayment(event);");
        assert_eq!(
            rows.iter().map(row_target).collect::<Vec<_>>(),
            [None, Some((LineSide::New, 86)), Some((LineSide::Old, 87)), Some((LineSide::New, 87)), Some((LineSide::New, 88))]
        );
    }

    /// a comment on a line replaces the one already there, in its place, and an empty one takes it away
    #[test]
    fn a_comment_on_a_line_replaces_the_one_there_in_its_place_and_an_empty_one_takes_it_away() {
        let first = put_comment(&[], comment("a.ts", 3, "one"));
        let both = put_comment(&first, comment("b.ts", 1, "two"));
        let edited = put_comment(&both, comment("a.ts", 3, "one, edited"));
        assert_eq!(texts(&edited), ["one, edited", "two"]);
        assert_eq!(texts(&put_comment(&edited, comment("a.ts", 3, "   "))), ["two"]);
        assert!(put_comment(&[], comment("a.ts", 3, "")).is_empty());
    }

    /// the same number on the old and the new side are two lines
    #[test]
    fn the_same_number_on_the_old_and_the_new_side_are_two_lines() {
        let both = put_comment(&put_comment(&[], old("a.ts", 5, "removed")), comment("a.ts", 5, "added"));
        assert_eq!(both.len(), 2);
        assert_eq!(texts(&drop_comment(&both, &both[0].key())), ["added"]);
    }

    /// comments read by file, then line
    #[test]
    fn comments_read_by_file_then_line() {
        let sorted = sorted_comments(&[comment("b.ts", 2, "b2"), comment("a.ts", 10, "a10"), comment("a.ts", 9, "a9"), old("a.ts", 9, "a9-old")]);
        assert_eq!(texts(&sorted), ["a9-old", "a9", "a10", "b2"]);
    }

    /// a path is given from the session folder when inside it
    #[test]
    fn a_path_is_given_from_the_session_folder_when_inside_it() {
        assert_eq!(session_path("/work/shop/server/billing.ts", "/work/shop"), "server/billing.ts");
        assert_eq!(session_path("/work/shop/server/billing.ts", "/work/shop/"), "server/billing.ts");
        assert_eq!(session_path("/work/shopping/a.ts", "/work/shop"), "/work/shopping/a.ts");
        assert_eq!(session_path("C:\\work\\shop\\a.ts", "C:\\work\\shop"), "a.ts");
    }

    const FRENCH: ReviewWords = ReviewWords {
        intro: |count| {
            if count == 1 {
                "Un commentaire de relecture sur tes changements, avec son fichier et sa ligne. Prends-le en compte :".into()
            } else {
                format!("{count} commentaires de relecture sur tes changements, chacun avec son fichier et sa ligne. Prends-les en compte :")
            }
        },
        removed_line: "ligne retirée, numéro dans la version d’avant",
    };

    /// the comments leave as one message, each under its path:line with the line quoted, a removed line said as such
    #[test]
    fn the_comments_leave_as_one_message_each_under_its_line() {
        let message = compose_review(
            &[
                LineComment {
                    code: "  return Math.min(30_000, 1_000 * 2 ** attempt);".into(),
                    ..comment("/work/shop/server/retry.ts", 101, "Ajoute un peu d'aléa\npour éviter les rafales.")
                },
                LineComment { code: "  await handlePayment(event);".into(), ..old("/work/shop/server/billing.ts", 87, "Pourquoi la retirer ?") },
                comment("/work/shop/server/billing.ts", 88, "Même transaction."),
            ],
            "/work/shop",
            &FRENCH,
        );
        assert_eq!(
            message,
            [
                "3 commentaires de relecture sur tes changements, chacun avec son fichier et sa ligne. Prends-les en compte :",
                "1. server/billing.ts:87 (ligne retirée, numéro dans la version d’avant)\n   > await handlePayment(event);\n   Pourquoi la retirer ?",
                "2. server/billing.ts:88\n   Même transaction.",
                "3. server/retry.ts:101\n   > return Math.min(30_000, 1_000 * 2 ** attempt);\n   Ajoute un peu d'aléa\n   pour éviter les rafales.",
            ]
            .join("\n\n")
        );
    }

    /// one comment is introduced in the singular
    #[test]
    fn one_comment_is_introduced_in_the_singular() {
        assert!(compose_review(&[comment("/w/a.ts", 1, "x")], "/w", &FRENCH).starts_with("Un commentaire de relecture"));
    }

    /// the comments of a session that is gone are forgotten, and so are empty lists
    #[test]
    fn the_comments_of_a_session_that_is_gone_are_forgotten_and_so_are_empty_lists() {
        let mut comments = Comments::default();
        comments.put("kept", comment("a.ts", 1, "x"));
        comments.put("gone", comment("b.ts", 1, "y"));
        comments.put("empty", comment("c.ts", 1, "z"));
        comments.clear("empty");
        comments.keep(&["kept", "empty"]);
        assert_eq!(comments.sessions().collect::<Vec<_>>(), ["kept"]);
    }

    /// what is being typed is kept when its field closes on its own, and given up when the user says so
    #[test]
    fn what_is_being_typed_is_kept_when_its_field_closes_on_its_own_and_given_up_when_the_user_says_so() {
        let mut comments = Comments::default();
        comments.type_in("s", comment("a.ts", 3, "half a tho"));
        comments.keep_draft();
        comments.keep_draft();
        assert_eq!(texts(comments.of("s")), ["half a tho"]);
        assert!(comments.draft().is_none());
        comments.type_in("s", comment("a.ts", 3, " "));
        comments.keep_draft();
        assert_eq!(texts(comments.of("s")), ["half a tho"], "an emptied field leaves the comment there");
        comments.type_in("s", comment("b.ts", 1, "no"));
        comments.drop_draft();
        comments.keep_draft();
        assert_eq!(comments.of("s").len(), 1);
        comments.remove("s", &comments.of("s")[0].key());
        assert_eq!(comments.sessions().count(), 0);
    }

    #[test]
    fn the_changes_of_a_session_are_read_from_the_message() {
        let message = r#"{"t":"changes","sessionId":"a","changes":{"files":[{"path":"/w/a.ts","status":"modified","added":1,"removed":2,"patch":"@@ -1 +1 @@\n-a\n+b\n"},{"path":"/w/b.bin","status":"added","added":0,"removed":0,"patch":"","binary":true,"truncated":true},{"path":"/x","status":"outside","added":0,"removed":0,"patch":""},{"path":"/w/c","status":"deleted","added":0,"removed":0,"patch":""}],"added":1,"removed":2,"touched":6}}"#;
        let (session, changes) = changes_message(message).expect("changes");
        assert_eq!((session.as_str(), changes.added, changes.removed, changes.touched), ("a", 1, 2, 6));
        let [a, b, c, d] = &changes.files[..] else { panic!("{changes:?}") };
        assert_eq!((a.status, a.binary, a.truncated, a.patch.as_str()), (Status::Modified, false, false, "@@ -1 +1 @@\n-a\n+b\n"));
        assert_eq!((b.status, b.binary, b.truncated), (Status::Added, true, true));
        assert_eq!((c.status, d.status), (Status::Outside, Status::Deleted));
        assert_eq!(changes_message(r#"{"t":"terminalOutput","data":"changes"}"#), None);
        assert_eq!(changes_message("not json"), None);
    }
}
