# The terminal in Rune

`native/core/src/state/workspace/terminal.rs` (the emulator, `alacritty_terminal` 0.26) and `native/app/src/screens/terminal/` (the panel). The shells of a session, each in a tab, run by the server with the messages of the page's terminal; nothing of the server changes. Shown alone with `--part terminal`. Measured on macOS (Apple silicon), 23 Dec 2026. No Rune window was opened on a screen for these measures.

**It works in Rune.** `less`, `vi` and `top` draw as they should, and 100,000 lines from a real shell never held a frame for more than 13 ms.

## What it does

- The shells of the session, one tab each: a running one is attached and replayed, and a new one can be opened or closed. A replay answers none of the program's old questions. The panel's height can be dragged.
- Search with Cmd+F (Ctrl+Shift+F off macOS) or the button of the bar: capitals and accents ignored, over the wrapped rows and the history, the latest match first, as in a conversation.
- The 16 colours of `src/design/terminal-palette.ts` (a test compares them), where a dark window style puts its own tones in place of red, green, yellow, blue and magenta. 256 and true colours, at a contrast of 4.5 at least. Bold, dim, italic, underlines, strikethrough, reverse.
- Wide and combined characters, box drawing, cursor shapes (hollow without the keyboard), the alternate screen, 5,000 lines of history, resize.
- Keys as `xterm` sends them, dead keys and input methods, bracketed paste, mouse reports and the wheel. Shift keeps the mouse for a selection.
- Selection by drag, double and triple click, copied without the blanks at the end of lines. Ctrl+C copies it when there is one, as in the page (off macOS the selection then goes, so the next Ctrl+C interrupts).
- Web addresses and the programs' own links open with Cmd+click (Ctrl+click off macOS), `http` and `https` only.
- A program that writes faster than it can be read: what waits stays under 2 MiB, the oldest is skipped. What the program asked of the terminal (full screen, paste mode, mouse, cursor) is kept, and so are enough lines to fill the history. When a hole is left in the history (huge lines, or a screen redrawn without a new line), it is said.
- When the server goes, the screen stays and what is typed is said not to be sent; the shell is attached again by itself when the server is back. A shell that ended, or went with its server, says so in its tab and stays until the tab is closed. A shell that cannot open says why, and the panel closes.

## What Rune gave

- `grid`: a terminal's rows as one element, each shaped once and kept while unchanged, with cells pinned to their column and a role a screen reader reads by line.
- `ime_cursor` and `on_ime`: dead keys and input methods for a caret the app draws itself.
- Headless tests that type, compose, paste, drag, turn the wheel, hold a modifier and read the addresses asked to open.

## What had to be built

- The cell width: Rune gives no font measure, so a hidden line of 50 letters is laid out and read back.
- Everything between the grid and the program: keys, mouse, selection, links, the cursor's shapes.
- Reading output in pieces of 256 KiB a frame, so that a flood never holds the window.

## Measured

| | |
| --- | --- |
| `seq 1 100000` from a real shell, release, headless | read in 0.23 s, longest frame 12.6 ms |
| 100,000 coloured lines in one message (`cargo test --release -p snowkite-rune flood -- --ignored --nocapture`) | 2 frames, longest 7.2 ms |
| `yes` for 10 s in a real shell, then Ctrl+C | the answer shows 64 ms later, at most 1.8 MiB waiting, longest frame 8.3 ms |
| The window drawing while a shell prints 100,000 lines | no frame over 16.67 ms after the first |

## Not there

- Focus reports (mode 1004), and Option as Meta for typed characters on macOS (Option+Left and Right move by words).
- Dragging past the edge scrolls only while the pointer moves.

Not tried: a real window with a real keyboard and input method, a screen reader, Windows, Linux.
