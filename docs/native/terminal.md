# The terminal in Rune

`native/core/src/terminal.rs` (the emulator, `alacritty_terminal` 0.26) and `native/app/src/parts/terminal.rs` (the window). One shell of a session, run by the server with the messages of the page's terminal; nothing of the server changes. Shown alone with `--part terminal`. Measured on macOS (Apple silicon), Rune at the revision pinned in `Cargo.toml`, 23 Dec 2026. No Rune window was opened on a screen.

**It works in Rune.** `less`, `vi` and `top` draw as they should, and 100,000 lines from a real shell never held a frame for more than 13 ms.

## What it does

- The shell of the first session: a running one is attached and replayed, else one is opened at the size of the window. A replay answers none of the program's old questions.
- The 16 colours of `src/design/terminal-palette.ts` (a test compares them), 256 and true colours, at a contrast of 4.5 at least. Bold, dim, italic, underlines, strikethrough, reverse.
- Wide and combined characters, box drawing, cursor shapes (hollow without the keyboard), the alternate screen, 5,000 lines of history, resize.
- Keys as `xterm` sends them, dead keys and input methods, bracketed paste, mouse reports and the wheel. Shift keeps the mouse for a selection.
- Selection by drag, double and triple click, copied without the blanks at the end of lines. Ctrl+C copies it when there is one, as in the page (off macOS the selection then goes, so the next Ctrl+C interrupts).
- Web addresses and the programs' own links open with Cmd+click (Ctrl+click off macOS), `http` and `https` only.
- A program that writes faster than it can be read: what waits stays under 2 MiB, the oldest is skipped. What the program asked of the terminal (full screen, paste mode, mouse, cursor) is kept, and so are enough lines to fill the history. When a hole is left in the history (huge lines, or a screen redrawn without a new line), it is said.
- A server that goes, a shell that ends or cannot open: said over the screen, which stays. Nothing is opened again until Enter is pressed.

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
| 100,000 coloured lines in one message (`cargo test --release -p atrium-rune flood -- --ignored --nocapture`) | 2 frames, longest 7.2 ms |
| `yes` for 10 s in a real shell, then Ctrl+C | the answer shows 64 ms later, at most 1.8 MiB waiting, longest frame 8.3 ms |
| The window drawing while a shell prints 100,000 lines | no frame over 16.67 ms after the first |

## Not there

- One shell, no tabs and no way to close it: the session's panel is not written yet.
- A blinking cursor, focus reports (mode 1004), Option as Meta on macOS (Option+Left and Right move by words).
- The colours of the window styles: one dark set and one light set.
- A server that stops answering without closing the connection is not noticed: what is typed waits and arrives when it answers again.
- Dragging past the edge scrolls only while the pointer moves.

Not tried: a real window with a real keyboard and input method, a screen reader, Windows, Linux.
