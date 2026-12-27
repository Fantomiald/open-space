# A long selection and a search in the conversation

`native/app/src/screens/conversation/thread/{find,list}.rs` and `native/core/src/state/thread/search.rs`. Not built in GPUI. Measured on macOS (Apple silicon), Rune at the revision pinned in `Cargo.toml`, 22 Dec 2026. "Tried" means run here; "read" means taken from the source. No Rune window was opened on a screen for these measures.

## In Rune

| | |
| --- | --- |
| Time from first line to working | about 20 minutes, reading Rune's source included |
| Failed builds | 1 (a test helper expected the wrong type) |
| Corrections after it built | 1: a focused text field keeps Escape, so the field itself has to close the bar |
| Lines, without tests | 80 in the core, 189 added to the conversation, 1 in `lib.rs` (the window's keys) |
| Tests | 8 in the core, 18 in the conversation |

In the window: Cmd+F (Ctrl+F elsewhere, read) or the Search button, every match marked with the one in view marked more strongly, "3 of 17", Enter and Shift+Enter or the arrows, Escape or the cross.

## What Rune gave (tried)

- The long selection, whole. A drag held past the edge scrolls by itself, and what is copied includes the rows that are no longer built, rebuilt as text for the copy. It survives text arriving at the end, and the server going away. It stops scrolling when the window loses the keyboard. No code of ours for any of it.
- Marks on Markdown by place in its source, without moving the text: across bold and code, in tables and code blocks. The text each block shows, with the way back to the source.
- Marks on plain text, in the same colours.
- A scroll to a mark in a row that is not built.

## What had to be built

- The folding and the matching, in the core, so that they are those of the page (`shared/search.ts`): capitals and accents ignored, no two matches over each other. Rune has a folding of its own (read, not used): there an accent in the query asks for the accent.
- The texts each kind of row shows, so that what is counted is what is marked.
- The bar. Rune's kit has one (`FindBar`), behind a feature this window does not turn on (read).

## What is missing or differs

- The line of a run of tool calls cannot be selected: a selection goes over it and the copy leaves it out.
- A command shown as one line, alone or in a run of calls, is cut: a match in the part cut off is counted and cannot be seen. A call drawn with its output wraps.
- The text in a drawn diagram is not searched.
- A match stays inside one block: it does not go from a paragraph to the next, or from a table cell to the next.
- While a match is in view, new text is counted and the view stays where it is, also for a message of your own. The page goes back to the match in view each time the thread changes.
- Rune copies at most 10,000 rows or 4 MiB of one selection, and cuts the rest without saying so (read, not tried).
- Not tried: a screen reader, a real window, a trackpad, selecting by touch, a composition in the search field, a real Linux or Windows desktop (the tests run there in CI). There is no web build.

## Times (tried, release build, headless)

| Rows | Opening the bar | A letter typed | A piece of the message being written |
| --- | --- | --- | --- |
| 2,000 | 6 ms | 4 ms | 0.4 ms |
| 5,000 | 16 ms | 9 ms | 0.4 ms |

## Against the throwaway server (tried)

With made up sessions and a conversation of 910 rows: "READ the thrée files" found 390 matches, across plain and bold words; a drag held above the conversation selected back through it, and the copy pasted in the message box read as the messages do. With the server stopped in the middle, the bar, the marks and the copy still worked.
