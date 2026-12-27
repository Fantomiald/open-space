# The diff in Rune

`native/app/src/screens/git/code/` shows a changed file whole, in the place of the conversation (`GitCode.tsx`); `native/app/src/screens/changes/` the short diff of one edit (`DiffBlock.tsx`); `native/core/src/state/thread/diff.rs` the rows and the comments of both. `--part diff` shows the Git panel of the session the window opens on. Measured on macOS (Apple silicon), 25 Dec 2026.

## What it does

- One column, as on the page: a removed line by its number before, the others by the one after. A long line goes on under itself.
- The code is coloured by the language the file's name says. Only the lines in sight are built.
- Between two parts, one line shows `⋯` and the section's name.
- A file opened at a line has that line in the middle, once: the user reads on from there.
- `j` and `k` go to the next and the previous file, `v` marks it as read and goes on, Escape closes it. They are read before the shortcuts of the window, and left to a text field or a dialog.
- A comment opens from the button of the line under the pointer (reached with Tab, pressed with Enter) or from a click on the line. Comments are saved across a restart; a bar sends them all as one message or clears them. One whose line has left the file still leaves with the others.
- What a pull request says of a line is under it, with a field to answer. An answer that could not leave stays in its field.
- A selection of the code alone: no number, no mark.

## What differs from the page

- The next file opens at its first line; the page keeps how far the one before was scrolled.
- A blank line is named for a screen reader by what a press on it does.
- The words that changed inside a line are not marked, as on the page.
- Not tried: a screen reader, a trackpad, a composition in the comment field, Linux, Windows.

## Times (release build, headless)

| | |
| --- | --- |
| 5,000 lines in one file, from the press to the first frame | 4 ms |
| The slowest of 600 frames of scrolling through it | 3 ms (43 ms once, on a busy machine) |

`cargo test --release -p snowkite-rune` runs that measure; a debug build skips it.
