# The diff in Rune

`native/app/src/parts/diff.rs` and `native/core/src/diff.rs`: what `Changes.tsx` and `DiffBlock.tsx` show. `--part diff` shows the changes of the first conversation of the server. Measured on macOS (Apple silicon), Rune at the revision pinned in `Cargo.toml`, 23 Dec 2026. "Tried" means run here; "read" means taken from the source. No Rune window was opened on a screen.

## In short

It can be made with Rune, and most of it is there already: its kit has a diff view (`rune_kit::diff`), which draws the files the server sends, parsed from their patches. No library was added.

## What Rune gave (tried)

- A virtual list of the lines with both numbers, sticky file headers, long lines that scroll sideways with the numbers held in place.
- Coloured code by the file's extension, and the words that changed marked inside a line.
- The unchanged lines between two parts folded, with their count. With patches only, as the server sends them, it offers no button to unfold them.
- "added line 3: …", "removed line 3: …", "unchanged line 2: …" in the accessibility tree.
- A "+" on the line under the pointer, and Enter on the line the keyboard is on (arrows, `j`/`k` from part to part, `]`/`[` from file to file). What is put under a line (the comment, its field) is our own element.
- A selection of the code alone: no number, no mark.

## What had to be built

- The logic of the page in the core: the rows of a patch and of an edit, the comments, the one message they leave in (`compose_review`), with the cases of the TypeScript tests.
- The header of a file (status, folder and name, comments, the server's counts), the notes (not in git, binary, too long, cut), the comment cards and their field, the comments whose line has left the diff.

## What is missing or differs from the page

- No `+` nor `−` before a line: an added or removed line is told by its colour, a bar at its left and the column its number is in.
- A folded stretch says how many lines it holds and the `@@` header; the page shows the section only.
- A copy holds one side of the change: the added or the removed lines with those around them, not both.
- A line past 4 KB is cut with "…" (read in the source, tried).
- A comment opens from "+" or Enter, not from a click on the line.
- Comments are pending in memory: they are not saved across a restart, and there is no bar to send them yet.
- A renamed file is a removed one and a new one, as on the page: the server asks git not to pair them.
- English only. The short diff of the conversation is not drawn (its rows are in the core).
- The three cases of `edit-diff.test.ts` about the detailed actions of the thread are not carried: they test the conversation (`feed.ts`).
- Not tried: a screen reader, a real window, a trackpad, a composition in the comment field, Linux, Windows.

## Times (tried, release build, headless)

| | |
| --- | --- |
| 5,000 lines in one file, from the answer to the first frame | 15 to 22 ms |
| The slowest of 600 frames of scrolling through it | 6 to 26 ms |

`cargo test --release -p atrium-rune` runs that measure; a debug build skips it.
