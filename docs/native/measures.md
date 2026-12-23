# The measures on the three screens

React, GPUI and Rune with the same made up data and the same scenario ([how each side is driven](bench.md)), then today's server on Node and on Bun. Apple M4 Pro, macOS 27, 22 and 23 Dec 2026. Every figure here was taken (tried), none was read elsewhere. The tables are made from the files in [docs/measures](../docs/measures) by `table.ts`, which a test holds them to.

## In short

- Typing with 8 sessions writing, 95th percentile, median of 3 runs: React 22.6 ms, GPUI 19.5, Rune 20. All within about one frame at 60 Hz of each other.
- Longest pause: React 63.8 ms, GPUI 11.7, Rune 12.9. In the 10 minute run: 69.4, 22.9, 25.4.
- Memory after 10 minutes: React 804 MiB, GPUI 146, Rune 104.
- Start: React 655 ms, GPUI 293, Rune 98. **The Rune figure has no window to create**: it is not comparable.
- With the server on Node: React 314.5 MB, GPUI 157.9, Rune 180.9.

## Three runs of one minute

Medians of 3 runs. "Rendered" is one run where each frame is also rendered and read back. Memory counts all the screen's processes.

| | React | GPUI | Rune | GPUI, rendered | Rune, rendered |
| --- | --- | --- | --- | --- | --- |
| Typing p50, idle (ms) | 17.3 | 11.9 | 11.1 | 23.3 | 12.8 |
| Typing p95, idle (ms) | 21.3 | 18.7 | 18.4 | 33.8 | 21.5 |
| Typing p50, 8 writing (ms) | 16.1 | 11.2 | 11.2 | 19.5 | 14.2 |
| Typing p95, 8 writing (ms) | 22.6 | 19.5 | 20 | 70.3 | 23.4 |
| Longest pause, 8 writing (ms) | 63.8 | 11.7 | 12.9 | 357.1 | 31.8 |
| Pauses over 50 ms, 8 writing | 22 | 0 | 0 | 3 | 0 |
| Processor, nothing going on (% of a core) | 7.8 | 3 | 1 | 3 | 0.8 |
| Processor, typing idle (%) | 30.6 | 7.2 | 3.7 | 16.8 | 4.5 |
| Processor, 8 writing (%) | 44.3 | 6.7 | 10.4 | 11.3 | 8.8 |
| Draws a second, 8 writing | 10 | 9 | 9 | 9 | 10 |
| Memory at start (MiB) | 883 | 149 | 305 | 295 | 360 |
| Memory at the end (MiB) | 645 | 149 | 103 | 188 | 166 |
| Start (ms) | 655 | 293 | 98 | - | - |
| Typing p95, 8 writing, each run (ms) | 23.8, 22.1, 22.6 | 19.3, 19.5, 19.6 | 18.9, 20, 20.1 | 70.3 | 23.4 |
| Load at the start of each run | 4.7, 3.7, 2.9 | 3.3, 4.8, 4 | 3.3, 4.2, 3.4 | 3.6 | 6.8 |

## One run of ten minutes

| | React | GPUI | Rune | GPUI, rendered | Rune, rendered |
| --- | --- | --- | --- | --- | --- |
| Typing p50, idle (ms) | 17.7 | 11.9 | 11.6 | 21.4 | 15.5 |
| Typing p95, idle (ms) | 21.8 | 19.4 | 19.2 | 30.7 | 23.6 |
| Typing p50, 8 writing (ms) | 15.8 | 11.6 | 11.8 | 22 | 16.6 |
| Typing p95, 8 writing (ms) | 23.1 | 18.7 | 20.7 | 29 | 24.1 |
| Longest pause, 8 writing (ms) | 69.4 | 22.9 | 25.4 | 33.4 | 45 |
| Pauses over 50 ms, 8 writing | 194 | 0 | 0 | 0 | 0 |
| Processor, nothing going on (% of a core) | 8.2 | 2.4 | 1.2 | 2 | 0.8 |
| Processor, typing idle (%) | 29.9 | 8.5 | 4.1 | 15.2 | 6.3 |
| Processor, 8 writing (%) | 41.8 | 6.2 | 9.2 | 15.7 | 12.4 |
| Draws a second, 8 writing | 7 | 7 | 6 | 7 | 7 |
| Memory at start (MiB) | 882 | 263 | 305 | 326 | 360 |
| Memory at the end (MiB) | 804 | 146 | 104 | 182 | 142 |
| Start (ms) | 686 | 297 | 97 | - | - |
| Typing p95, 8 writing, each run (ms) | 23.1 | 18.7 | 20.7 | 29 | 24.1 |
| Load at the start of each run | 4.7 | 2.9 | 2.5 | 3 | 2.9 |

## Taken again

In the first series, "GPUI, rendered" had a 357 ms pause and a typing p95 of 70.3 ms. GPUI alone was run again (one run of one minute): the pause and the typing figure came back to what the 10 minute run and the earlier report show. The first figures were a single bad run, and are left in the table above as taken.

| | GPUI | GPUI, rendered |
| --- | --- | --- |
| Typing p50, idle (ms) | 9 | 23.1 |
| Typing p95, idle (ms) | 16.1 | 31.7 |
| Typing p50, 8 writing (ms) | 10.4 | 21.3 |
| Typing p95, 8 writing (ms) | 17.9 | 29 |
| Longest pause, 8 writing (ms) | 10.6 | 59.9 |
| Pauses over 50 ms, 8 writing | 0 | 1 |
| Processor, nothing going on (% of a core) | 1 | 2.8 |
| Processor, typing idle (%) | 2.2 | 17.3 |
| Processor, 8 writing (%) | 5 | 14.1 |
| Draws a second, 8 writing | 9 | 9 |
| Memory at start (MiB) | 166 | 294 |
| Memory at the end (MiB) | 158 | 150 |
| Start (ms) | 295 | - |
| Typing p95, 8 writing, each run (ms) | 17.9 | 29 |
| Load at the start of each run | 9.3 | 6.8 |

## Against the GPUI report

The React figures of the three runs are all within 25 % of those of [the GPUI report](../gpui/docs/REPORT.md). Not so for GPUI:

| Figure | Report | Three runs | Taken again | Why |
| --- | --- | --- | --- | --- |
| Processor, nothing going on (%) | 2.2 | 3 | 1 | a point of a core either way is noise on a shared computer |
| Processor, 8 writing (%) | 4.8 | 6.7 | 5 | noise: taken again, it is back beside the report. The 10 minute run read 6.2 |
| Rendered: typing p95, 8 writing (ms) | 25.7 | 70.3 | 29 | one bad run |
| Rendered: longest pause (ms) | 39.2 | 357.1 | 59.9 | one bad run. The second take is still above the report, the 10 minute run (33.4) is not |
| Rendered: pauses over 50 ms | 0 | 3 | 1 | as above |
| Rendered: memory at start (MiB) | 180 | 295 | 294 | it moves from one session to the next, as the report already says (326 in the 10 minute run) |

## The load

The computer was not idle: a music player took one to two cores throughout, and other builds came and went. The load at the start of each run is in the tables (2.5 to 6.8 in the two series, 9.3 and 6.8 for the second take). The server was measured after a load of 3.8.

## The server on Node and on Bun

`measure.ts`, 200 made up sessions, 8 writing for 20 s, median of 3 runs. These sizes are in MiB and count the pages, unlike the server line of the next table.

| | Node | Bun |
| --- | --- | --- |
| Size with what must ship (MiB) | 127.1 | 145.3 |
| The same, gzipped (MiB) | 40.9 | 69.4 |
| Start to first answer (ms) | 308.2 | 375.6 |
| Memory idle (MiB) | 135 | 104 |
| Memory, 8 writing, peak (MiB) | 136 | 108 |
| Output to client p50 (ms) | 1 | 1 |
| Output to client p95 (ms) | 2 | 2 |

## Size with what must ship

MB of 1,000,000 bytes. `size.ts` adds up files: the React column is the Mac app as built, the others are sums of parts that no package was made of.

| | React | GPUI, Node | GPUI, Bun | Rune, Node | Rune, Bun | Rune, Node, Rune phone page |
| --- | --- | --- | --- | --- | --- | --- |
| Program | 301.1 | 24.7 | 24.7 | 47.7 | 47.7 | 47.7 |
| Fonts of the page | 0.5 | 0.5 | 0.5 | 0.5 | 0.5 | 0.9 |
| Server | 4.7 | 4.7 | 2.4 | 4.7 | 2.4 | 4.7 |
| Node or Bun | - | 119.9 | 141.4 | 119.9 | 141.4 | 119.9 |
| Terminal library | 0.2 | 0.2 | - | 0.2 | - | 0.2 |
| Phone page | 8 | 8 | 8 | 8 | 8 | 25.2 |
| **Total** | 314.5 | 157.9 | 177 | 180.9 | 200 | 198.5 |

- The fonts a native program uses are inside it or in the system. The line counts the font files of the phone page.
- The terminal library is node-pty. Bun has its own, inside its program. Neither prototype has a terminal emulator that would ship: the size of one is not in any column.
- Phones keep the React page in every column but the last, where the page is the Rune web build, raw ([what it costs to download](phone.md)).
- A mod is drawn by the system's web view in the native programs: nothing ships for it.

## Not taken

- A Rune window: its start, its rendering and presenting of frames, its memory with the surfaces. The bench runs it without one.
- The two native windows on a lit screen (`--display`), a 120 Hz screen, the Electron app running (React is a headless Chrome).
- The start of the rendered runs, and any 3 run median for them.
- What a mod costs: the made up data has none.
- Linux and Windows, another Mac, battery.
- A server rewritten in Rust: not built.
- Compressed sizes of the screens, and installers.

## Per toolkit

No screen was changed for these measures: the scripts and programs were already there. Written here: `table.ts` and `size.ts` (about 130 lines, plus 60 of tests).

| | React | GPUI | Rune |
| --- | --- | --- | --- |
| Time from the first line to working | nothing to write | nothing to write | nothing to write |
| Failed builds | none | none | none |
| Corrections | none | none | none |
| Lines written for it | 0 | 0 | 0 |
| What the toolkit gave | the browser's own counts of long tasks and layouts | the frames of a hidden window, a render read back | a headless runtime on the graphics card, a render read back, a web build |
| What had to be built | nothing more | nothing more | nothing more |
| What is missing | a figure for the Electron app itself | the lit screen, not run | any figure of a real window |

## Again

```sh
npm ci && npm run build
node prototype/gpui/bench/compare.ts --minutes 1 --runs 3 --json prototype/docs/measures/runs-1min.json
node prototype/gpui/bench/compare.ts --minutes 10 --runs 1 --json prototype/docs/measures/run-10min.json
node prototype/gpui/bench/compare.ts --only gpui --runs 1 --json prototype/docs/measures/retake-gpui.json
(cd prototype/server/bun && npm ci && npm run build)
node prototype/server/measure.ts --server node --server bun --json prototype/docs/measures/server.json
```

For the sizes, build what ships and give `size.ts` the two programs, stripped. The Rune program built without `tooling` must never be started: it would open a window.

```sh
npm run app:build && npx electron-builder --mac dir --arm64 -c.mac.identity=- -c.mac.entitlements=desktop/build/entitlements.adhoc.plist -c.mac.entitlementsInherit=desktop/build/entitlements.adhoc.plist
prototype/web/build.sh
(cd prototype/gpui && cargo build --release && cp target/release/atrium-gpui /tmp/gpui-ship && strip /tmp/gpui-ship)
(cd prototype/rune && cargo build --release && mv target/release/atrium-rune /tmp/rune-ship && strip /tmp/rune-ship)
node prototype/docs/measures/size.ts /tmp/gpui-ship /tmp/rune-ship
node prototype/docs/measures/table.ts
node --test 'prototype/docs/measures/*.test.ts'
```
