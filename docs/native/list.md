# The session list and the message box in Rune

Measured on macOS (Apple silicon), Rust 1.100.1, Rune at `42a2073936bd98a4bc24c3029bb7245ebdb3808e`. "Tried" means run here; "read" means taken from the documentation or the source. The GPUI window had both pieces before, so its line counts are given and its time is not compared.

## The work

| | |
| --- | --- |
| Time from the first line to working | about 4 minutes, after about 8 minutes of reading Rune's source and building the empty crate for the first time (6 of them) |
| Failed builds, not counting tests written first | 1 (the corner radius is `radius`, a click is `on_press`, `scroll` takes a `ScrollSpec`) |
| Corrections after it built | 4: the virtual list panics without `.growth(..)` on the same element; row names in grey; dots at the top of their rows; a removed session took its draft without a word |
| Lines, without tests | list 113, message box 78 (GPUI: about 120 and 113) |

## What Rune gave (tried)

- A virtual list (`virtual_rows`): with 2,300 waiting sessions fewer than 100 rows are mounted, and `scroll_into_view` reaches a row that is not mounted.
- A text field (`text_input`) that sends on Enter and breaks the line on Shift+Enter by itself, keeps Enter for a composition in progress, and grows to eight lines (`auto_grow`, growth read).
- A draft per session is one `TextEdit` per session: the value holds the text, the caret and the undo.
- The ARIA list box helpers of `rune-kit`: each option is named and says its place in the list.
- Tests that press keys, compose, paste and click on a headless runtime, and read the accessibility tree.

## What had to be built

- The cursor of the list: arrows, Enter, the row under it, following it when the list is sorted again.
- The line above the box saying why a message did not go: too long, no server, or its session removed.
- In the tests, a stand-in server with its own WebSocket handshake: the crate has no test dependency to take one from.

## What is missing or not tried

- A message sent while the server has stopped answering leaves the box, and is lost if the connection then drops. The GPUI window does the same: the link keeps nothing.
- Pasting a picture does nothing and says nothing. The GPUI window says it is not handled.
- The list has no Home, End or Page keys and no scroll bar.
- A real input method, the system clipboard, VoiceOver and a window on screen were not tried: composition and paste were given to the headless runtime.
- Against the demo server of the bench, most of the 2,300 sessions are asleep, so 34 rows are listed and 31 mounted. The long list is in the tests.
- Linux, Windows and the web: not tried.
