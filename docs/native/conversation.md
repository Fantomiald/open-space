# The conversation in Rune

`native/app/src/screens/conversation/thread/` (Markdown in `screens/shared/media/prose.rs`), measured as it first was against the GPUI window's `feed.rs` (in commit `21df56f7`, not in this tree). Measured on macOS (Apple silicon), Rune at the revision pinned in `Cargo.toml`, 22 Dec 2026. "Tried" means run here; "read" means taken from the source. No Rune window was opened on a screen for these measures.

## The two toolkits, for this piece

| | Rune | GPUI |
| --- | --- | --- |
| Time from first line to working | about 55 minutes, about 20 of them reading Rune's source first | not measured here: it was written earlier |
| Failed builds | 2 (a theme has no colour for errors, `focusable` takes a bool, no `shrink_0`, then a colour cannot be a constant) | not measured |
| Corrections after it built | 4, listed below | not measured |
| Lines, without tests | 167 | 282 |
| Tests | 20 | 21 |

The corrections in Rune:

1. The button back to the end changed where the list sat in the tree, which made it a new list: it jumped to the end again. In a release build, scrolling then also crashed inside Rune (`paint/keep/slices.rs`, "range end index out of range"). Keeping the same elements around the list fixed both. The crash is Rune's: the tests reproduced it, it was not reduced further or reported.
2. A selection stopped at the end of a message: each `Markdown` is its own selection group. `.selection_group(false)` on what it returns lets the conversation be one.
3. 2,000 nested quotes did not crash, but their bars took the whole width and no word showed. Past 40 levels the message is now shown as written.
4. `text(..)` does not wrap unless asked: a long message of the user's ran off the side.

The last two were seen in pictures or found while looking at them, not by the tests written first.

## What Rune gave (tried)

- A virtual list built by index (`virtual_rows`) in a scroll view that follows its end and stays still when scrolled up (`stick_bottom`), with `on_at_bottom` and `scroll_to_bottom`.
- Markdown with coloured code, tables, mermaid diagrams drawn natively, raw HTML as text (`html_as_text`), incomplete Markdown while it is written (`streaming`).
- No crash on very deep input in a release build, on a 2 MiB thread. A debug build needs more stack than that: the test gives it 8 MiB, what a main thread has on macOS.
- A selection across messages, copied as it reads.
- A scroll bar that counts the rows never built.
- Roles in the accessibility tree: article, heading, list, list-item, table, row, column-header, cell, code, figure.
- Headless tests that scroll, press, drag, copy to a memory clipboard and read the addresses asked to open.

## What had to be built

- The rows (the user's words, a run of tool calls, an error) and their labels.
- The button back to the end.
- Which links may open (web and mail links only). Rune's own link menu is turned off, so that it cannot open the others (read).
- The limit on nesting.

## What is missing or differs

- A message nested too deep is shown as written as a whole. In GPUI only the deep block is, and the rest stays formatted.
- No syntax colour check in a test: seen in a picture only.
- A diagram's source is in the accessibility tree as the figure's description.
- Pictures written in Markdown are not loaded: their words are shown. Pictures attached or sent by a session are shown.
- Not tried: a screen reader, a trackpad, a person reading a conversation in a real window, a real Linux or Windows desktop (the tests run there in CI). There is no web build.

## Against the throwaway server (tried)

Raw HTML and a diagram drawn as expected. During "write for 20s", pictures taken a second apart show the text growing. With the server stopped in the middle, the line at the top says so and the conversation stays; the text being written stays too, until the server is back and says it again.
