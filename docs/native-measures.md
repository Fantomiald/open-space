# Speed and size of the native window

The native window beside today's app (its page), measured twice in full on 26 December 2026.

## What is worse

- **Longest pause.** The native window's worst freeze is about twice that of today's app: 302 ms against 136 in the first run, 299 against 147 in the second (medians). Over the six rounds it was 46, 241, 299, 302, 578 and 2822 ms, against 132 to 312 ms for the page. The 2822 ms round ran while the computer's load passed 70. The cause is not established. The bench draws the native window on its main thread and waits for each drawing, so other programs using the graphics card may lengthen its pauses, which a window on screen may not feel. This has to be settled before the native window replaces today's app.
- **Typing.** A key is shown about 6 ms later: 21 ms against 15 (p50), 36 to 39 against 22 to 25 (p95). Both sides draw at 60 frames a second, so part of each figure is the wait for the next frame. Why the native side takes longer is not known.

Memory, processor time, the size to download and installed, and in most rounds the number of pauses over 50 ms are better.

## The two runs

Each figure is the median of three rounds of 10 minutes, with the range seen.

| Figure | Page, run 1 | Native, run 1 | Page, run 2 | Native, run 2 |
|---|---|---|---|---|
| longest pause, ms | 136 (135 to 183) | 302 (241 to 2822) | 147 (132 to 312) | 299 (46 to 578) |
| typing p50, ms | 14.6 (13.6 to 14.9) | 21.2 (20.7 to 23.7) | 15 (14.7 to 15.9) | 20.9 (20.2 to 21) |
| typing p95, ms | 22 (21.8 to 26.9) | 38.5 (32.2 to 44.8) | 25.4 (20.3 to 39.9) | 36.1 (30.6 to 39) |
| start, ms | 883 (791 to 910) | 289 (148 to 1285) | 919 (840 to 1215) | 277 (131 to 1202) |
| pauses over 50 ms | 127 (104 to 163) | 73 (55 to 471) | 170 (124 to 183) | 4 (0 to 91) |
| processor, % of a core | 43.1 (42.3 to 44.1) | 35.8 (35 to 41.1) | 43.9 (40.6 to 49.2) | 36.6 (35.3 to 37) |
| memory after 10 minutes, MB | 907 (901 to 908) | 363 (361 to 364) | 915 (907 to 922) | 363 (361 to 364) |
| download, dmg, MB | 126.1 | 93.4 | 126.1 | 93.4 |
| download, zip (updates), MB | 125.6 | 93 | 125.6 | 93 |
| installed, MB | 306.4 | 271.4 | 306.4 | 271.4 |

For every figure, the ranges of the two runs overlap. For the native window's pauses they are very wide: one run says little about them.

In each run the first round of the native window starts in 1.2 to 1.3 s and the next ones in 0.13 to 0.29 s. Each run builds a new program, and macOS likely checks it at its first launch. The median is that of a later launch.

## What was measured

- Native window: commit `9493f4cb`. Today's app: commit `66f7d6e5`.
- Apple M4 Pro (14 cores, 24 GB), macOS 27.2.1, 26 December 2026.
- Two runs one after the other, three rounds on each side in each.
- **The computer was not idle.** Its one minute load average, read every minute, went from 1.9 to 76 in the first run (median 6.4) and from 2.3 to 14 in the second (median 4.2). Rust builds, a browser and other desktop programs ran at times.

## Run it

On macOS, after `npm ci`, with Rust and Chrome installed:

```sh
npm run speed -- --native --base 66f7d6e5 --json figures.json   # one run: 3 rounds of 10 minutes on each side, over an hour
```

It builds both sides, measures them in turns, packages both apps with `npm run app` and weighs them. Each figure is the median of the rounds with the range seen. "No clear difference" means the two ranges overlap. Nothing is judged, and the exit code only says whether it could measure.

`npm run speed` without `--native` is the page against its base, as before.

## What a figure is

Both sides have a server of their own checkout on the same made up data: 2,300 sessions, 8 of them writing, one long conversation open, 120 keys typed 90 ms apart in a window of 1728 × 1030 points at 2 pixels per point.

| Figure | What it is |
|---|---|
| typing | from a key to the frame of the screen's main thread that holds it |
| longest pause, pauses over 50 ms | gaps between two beats of a 5 ms timer on the main thread, over the typing and the rest of the minutes |
| processor | of the screen's processes while the keys are typed, in percent of one core |
| memory | physical footprint of the screen's processes at the end of the minutes, as Activity Monitor counts it |
| start | from starting the program to the conversation drawn and still, the server already up |
| download, installed | the dmg and the zip of `npm run app` for this computer's chip, and the files of the app once installed |

## What is not inside

- **No window on screen.** Today's app is its page in a headless Chrome, the engine of its Electron window: Electron's main process is not in the memory, the processor or the start. The native window runs on the toolkit's headless runtime: no window surface, and nothing is shown by the system.
- **Typing stops before the picture.** Neither side counts the time the GPU takes to draw and the screen to show a frame. The native window's GPU work is in its pauses, not in its typing figure.
- **The server** is left out of both: it is measured by `npm run speed`.
- One computer, macOS only. Windows and Linux are not measured.
