# The bench on the Rune screen

`prototype/gpui/bench` (compare.ts, native.ts) and `prototype/rune/src/bench.rs`. Measured on macOS (Apple silicon), Rust 1.100.1, Rune at `42a2073936bd98a4bc24c3029bb7245ebdb3808e`, 22 Dec 2026. "Tried" means run here; "read" means taken from the source. No Rune window was opened.

## How each side is driven

The three screens get the same made up data, the same size (1728 x 1030 at 2 pixels per point) and the same scenario. The two native programs take the same lines on their standard input and answer in the same words.

| | React | GPUI | Rune |
| --- | --- | --- | --- |
| What runs | headless Chrome | a release build, a real window never shown, drawn by hand | a release build, no window: Rune's headless runtime, on a graphics device |
| When it draws | the browser's frames | 60 times a second, when the window changed | stepped 60 times a second; a draw is a step whose primitives differ from the last |
| A key is timed | from the event to the paint | from the line's arrival to the end of the draw that holds it | the same |
| With `--display` | unchanged | on screen, timed to the presented frame | left out |

Why Rune has no window: it asks for no drawable when a window is not on screen (read, `layer_occluded`), and an earlier try here saw no frame in a hidden window. Nothing public draws one by hand (read).

The program opens nothing, and the bench still starts it under `no-window.sb`, which keeps it from the window server.

## What is inside and outside each figure

| | GPUI, hidden window | Rune, headless runtime |
| --- | --- | --- |
| Inside | the app, layout, paint, glyphs rasterised and put in the atlas, the window and its AppKit application | the app, layout, paint, glyphs rasterised, the graphics device and its pipelines; the draws of the start are also rendered on the card, so that a frame and its glyphs are in memory |
| Outside | rendering and presenting each frame | the window, AppKit, the input method, accessibility; rendering each frame after the start, glyphs that appear after the start are not uploaded |

So:

- `startMs` of Rune has no window to create. It is not the time a user would wait for a Rune window.
- A key goes straight to Rune's runtime, not through winit or an input method. GPUI's goes through its own key dispatch, without AppKit either.
- Memory of Rune is without a window's surfaces. Render only at the start matters: without it the program showed 30 MB, with it about 100 MB (tried, one run each).
- The `rune-picture` run renders every draw and reads it back, as `gpui-picture` does: the upper figure.
- Read right after the start, Rune's memory is high: about 300 MB in both short runs, and about 100 MB at their end. The first reading is not what the program keeps (cause not looked for).
- React's `drawsPerSecond` counts layouts of the page, not frames.

## A short run

`compare.ts --minutes 0.2 --runs 1`, once, on a machine busy with other builds (load 20 to 38). It shows that the three sides run; it is not a measure.

| | React | GPUI | Rune | GPUI picture | Rune picture |
| --- | --- | --- | --- | --- | --- |
| Draws per second, 8 sessions writing | 18 (layouts) | 17 | 18 | 16 | 18 |
| Keys sent and answered | 250 | 250 | 250 | 250 | 250 |

## The work

| | |
| --- | --- |
| Time from the first line to working | about 4 minutes for the Rune program, after about 6 minutes of reading Rune's source; the bench and its comparison working on three screens about 20 minutes after the first line |
| Failed builds, not counting tests written first | 1 (the stepper is under `rune::tooling`, and the focused key behind the test helpers) |
| Corrections after it built | 2: draw what waits before every key, as the GPUI driver does; render the draws of the start, for the memory figure |
| Lines, without tests | `bench.rs` 340 (GPUI's: 320); 59 lines changed or added in compare.ts and native.ts |

GPUI's bench was written before, so its time is not compared.

## What Rune gave (tried)

- A headless runtime that takes keys and clicks as a window does, and builds the same primitives.
- A stepper on a real graphics device, without a window server, that renders and reads back.

## What had to be built

- The loop: standard input, the 60 Hz steps, the 5 ms beat, App Nap off.
- Telling a step that drew something from one that did not: Rune does not say, so the primitives are compared.

## What is missing or not tried

- No way to draw or to time a window that is not on screen, and no run with the window on screen for Rune.
- The caret did not blink in this runtime: with the message box focused and nothing typed, no draw in 3 seconds (tried). GPUI's hidden window was not checked for the same.
- The made up data of the bench has no mod: no side draws one, and what a mod costs is in none of the figures.
- Images that arrive after the start, and animations that run in the shader alone, would not count as a draw (read). The scenario has neither.
- A 10 minute run, and figures on a quiet machine: not done here.
