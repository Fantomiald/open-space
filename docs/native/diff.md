# The diff in Rune

`native/app/src/screens/changes/` and `native/core/src/state/thread/diff.rs`: what `Changes.tsx` and `DiffBlock.tsx` show. `--part diff` shows the changes of the session the window opens on. Measured on macOS (Apple silicon), 23 Dec 2026. "Tried" means run here; "read" means taken from the source. No Rune window was opened on a screen for these measures.

## In short

It is made with Rune. The panel draws the files the server sends as its own virtual list, from rows the core parses out of their patches. No library was added.

## What it does

- A virtual list of the lines with both numbers and their sign, and long lines that scroll sideways with the numbers held in place. File headers scroll away with their lines.
- Each line has one colour, by whether it was added, removed or kept.
- Between two parts, one line shows `⋯` and the section's name, as on the page.
- A screen reader reads the words of each line; the sign is hidden from it, and the comment button names the line.
- A comment opens from the button on the line under the pointer (reached with Tab, pressed with Enter) or from a click on the line. Comments are saved across a restart, and a bar sends them all as one message or clears them.
- A selection of the code alone: no number, no mark.
- The header of a file (status, folder and name, comments, the server's counts), the notes (not in git, binary, too long, cut), the comments whose line has left the diff.
- The panel is in English and French.

## What is missing or differs from the page

- The code is not coloured by language, and the words that changed inside a line are not marked.
- No arrow, `j`/`k` or `]`/`[` keys to move from line, part or file.
- A file's diff past 80 KB is cut by the server, and the panel says so.
- A renamed file is a removed one and a new one, as on the page: the server asks git not to pair them.
- The conversation shows only how many lines an edit added and removed, not its short diff.
- Not tried: a screen reader, a real window, a trackpad, a composition in the comment field, Linux, Windows.

## Times (tried, release build, headless)

Taken with the first version of the panel, on the toolkit's own diff view; not measured again since.

| | |
| --- | --- |
| 5,000 lines in one file, from the answer to the first frame | 15 to 22 ms |
| The slowest of 600 frames of scrolling through it | 6 to 26 ms |

`cargo test --release -p atrium-rune` runs that measure; a debug build skips it.
