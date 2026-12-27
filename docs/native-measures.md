# Speed and size of the native window

The native window beside today's app (its page), measured on 26 December 2026.

## What is worse, or was

- **Typing, as the 10 minute rounds time it.** A key is shown after 21 ms against 15 (p50) and 36 against 24 (p95). The cause is the bench, not the window: after each drawing the bench waits for the graphics card, which a window on screen does not do, and a key that arrives meanwhile waits too. Measured without that wait, the native window takes 14 ms (p50) and 22 ms (p95), the page's level.
- **Longest pause on a busy computer.** In the first two runs the native window's longest pause was twice the page's: 302 ms against 136, and 299 against 147 (medians). Those pauses include the wait for the graphics card, and other programs were running. On a quiet computer it is 42 ms, and 29 ms without the wait. The native window was not measured on a busy computer without the wait, and the page was not measured again on a quiet one.

Memory, processor time, the size to download and installed, the longest pause on a quiet computer and the number of pauses over 50 ms are better.

## The figures

Each figure is a median with the range seen. The page's are from six rounds of 10 minutes (runs 1 and 2), the native window's from the last three.

| Figure | Page, 6 rounds | Native window, 3 rounds |
|---|---|---|
| longest pause, ms | 142 (132 to 312) | 42 (41 to 49) |
| longest pause without the wait for the GPU, ms | | 29 (29 to 32) |
| pauses over 50 ms | 145 (104 to 183) | 0 (0 to 0) |
| typing p50, ms | 14.8 (13.6 to 15.9) | 20.9 (20.6 to 21.3) |
| typing p95, ms | 23.7 (20.3 to 39.9) | 35.8 (33 to 36.2) |
| processor, % of a core | 43.5 (40.6 to 49.2) | 34.8 (34 to 35) |
| memory after 10 minutes, MB | 908 (901 to 922) | 363 (362 to 386) |
| start, ms | 897 (791 to 1215) | 126 (121 to 940) |
| download, dmg, MB | 126.1 | 93.4 |
| download, zip (updates), MB | 125.6 | 93 |
| installed, MB | 306.4 | 271.4 |

**The page's rounds ran on a busier computer than the native window's** (see the load below), which flatters the native window's pauses. In five of the page's six rounds the longest pause stayed between 132 and 183 ms whatever the load.

In each run the first round of the native window starts in 0.9 to 1.3 s and the next ones in 0.12 to 0.29 s. Each run starts a new copy of the program, and macOS likely checks it at its first launch.

### Typing with and without the wait

Typing is timed in the first seconds of a round, so three short rounds of each were run, in turns.

| Figure | With the wait | Without |
|---|---|---|
| typing p50, ms | 20.3 (19.2 to 20.8) | 14.2 (13.9 to 14.9) |
| typing p95, ms | 32.8 (32.4 to 32.9) | 21.9 (21.1 to 22.5) |

### Every round of the native window

| When | Commit | Longest pause, ms | Pauses over 50 ms | Load (1 minute) |
|---|---|---|---|---|
| run 1 | `9493f4cb` | 241, 2822, 302 | 73, 471, 55 | 1.9 to 76, median 6.4 |
| run 2 | `9493f4cb` | 578, 46, 299 | 91, 0, 4 | 2.3 to 14, median 4.2 |
| one round with its pauses split | `ae244675` | 51 | 2 | 2.2 to 3.4 |
| last three | `758eb616` | 42, 49, 41 | 0, 0, 0 | 0.5 to 1.9, median 1.1 |

The 2822 ms round ran while another program loaded the computer past 70. It is in the range, not left out. A trial of one minute, run to check the command, is not counted.

The two first runs agree: their ranges overlap for every figure, very widely for the native window's pauses. The last three rounds agree with them on typing, processor and memory (one round used 22 MB more). Their pauses are at the low end of what the two runs saw.

The window's code is the same at the three commits: between them only the bench changed.

## With the server in Rust in the app

Measured at `3ccd0a2a`, 26 December 2026, on the same Mac: the app now starts `snowkite-server` and ships no Node. One round of 10 minutes of the native window alone (`npm run speed -- --native --alone --rounds 1 --minutes 10`), and the package weighed. Today's app was not measured again, it did not change: its figures and sizes are those of runs 1 and 2 (`9493f4cb`).

| Figure | This round (`3ccd0a2a`) | Last three rounds (`758eb616`) |
|---|---|---|
| longest pause, ms | 80 | 42 (41 to 49) |
| longest pause without the wait for the GPU, ms | 67 | 29 (29 to 32) |
| pauses over 50 ms | 1 | 0 (0 to 0) |
| typing p50, ms | 20.4 | 20.9 (20.6 to 21.3) |
| typing p95, ms | 35.3 | 35.8 (33 to 36.2) |
| processor, % of a core | 34.5 | 34.8 (34 to 35) |
| memory after 10 minutes, MB | 384 | 363 (362 to 386) |
| start, ms | 933 | 126 (121 to 940) |
| download, dmg, MB | 68.5 | 93.4 |
| download, zip (updates), MB | 68.1 | 93 |
| installed, MB | 180.2 | 271.4 |
| the server's start, ms | 692 | |
| the server's memory while 8 sessions write, MB | 112 | |

The app is 25 MB smaller to download and 91 MB smaller once installed. Typing, processor and memory are as before. The start is that of a run's first round, which is slow as in the earlier runs. The one pause over 50 ms came while the computer was not quiet (load 5.4 at the start of the round, 4.7 at the pause, other programs running), most of it spent building the frame: it was not measured again on a quiet one.

### The start, over several rounds

Measured at `fdfd59be`, 26 December 2026, on the same Mac (M4 Pro, macOS 27.2): seven short rounds of the native window on the Rust server (`npm run speed -- --native --alone --rounds 7 --minutes 0.2`), one after the other. The first one is left aside: it is the slow one of every run.

| Figure | Rounds 2 to 7, median (range) | First round |
|---|---|---|
| start of the window, the server already up, ms | 106 (105 to 107) | 920 |
| start of the server, up to its pairing link, ms | 269 (266 to 275) | 794 |

Today's app starts in 897 ms (791 to 1215) by the same measure of the window, on the Node server, in runs 1 and 2: it was not measured again. The load was 5.6 when the command started and 2.2 when it ended.

## Where the time of a pause goes

The bench now says, for each pause over 50 ms, where the time went. The quiet round with two of them, in milliseconds:

| Part of the pause | First | Second |
|---|---|---|
| building the frame | 12.2 | 13.4 |
| building it a second time, in the headless runtime | 7 | 12.3 |
| news of the server and each screen's turn | 6 | 7.7 |
| encoding and submitting the drawing | 0.7 | 0.9 |
| **waiting for the GPU** | 21.4 | 14 |
| thread not running, or anything else | 2.7 | 2.9 |
| whole pause | 50.1 | 51.1 |

The last three rounds had no pause over 50 ms.

A window on screen does not wait for the GPU. In the toolkit (Rune at `a29d16a`):

- the headless runtime times each drawing with GPU timestamps and blocks until they can be read: `GpuTimer::read_ms` in `rune-host/src/app/headless_stepper/timings.rs`, on by default (`HeadlessStepperConfig::gpu_timestamps`);
- the real window presents and goes on: `rune-host/src/window/host/render/submit.rs` waits on macOS only for the first frame of a window;
- when the GPU is behind, the real window does not stall either: `rune-gpu/src/metal/surface.rs` reports a timeout and the frame is drawn later.

So every pause is given twice: whole, and less the wait measured in it.

## What was measured

- Native window: commits in the table above. Today's app: commit `66f7d6e5`.
- Apple M4 Pro (14 cores, 24 GB), macOS 27.2.1, 26 December 2026.
- Runs 1 and 2: three rounds on each side in each, over an hour each. Rust builds, a browser and other desktop programs ran at times.
- Sizes are from runs 1 and 2. Nothing that ships has changed since.

## Run it

On macOS, after `npm ci`, with Rust and Chrome installed:

```sh
# runs 1 and 2: 3 rounds of 10 minutes on each side, over an hour, both apps packaged and weighed
npm run speed -- --native --base 66f7d6e5 --json figures.json

# the last three rounds: the native window alone, not weighed, about half an hour
npm run speed -- --native --alone --rounds 3 --minutes 10 --json figures.json

# typing with and without the wait: each of the two, three times in turn
npm run speed -- --native --alone --rounds 1 --minutes 0.1
npm run speed -- --native --alone --rounds 1 --minutes 0.1 --no-gpu-wait
```

Each pause over 50 ms is written on the error output as `long pause {...}`, with its time, the load and its parts.

Each figure is the median of the rounds with the range seen. "No clear difference" means the two ranges overlap. Nothing is judged, and the exit code only says whether it could measure.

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
- **A second build of each frame.** The headless runtime builds the frame again before drawing it, which a window on screen does not. That time stays in the native window's pauses and typing, so they are on the high side.
- **Typing stops before the picture.** Neither side counts the time the GPU takes to draw and the screen to show a frame. The page's GPU work is in another process.
- **The server** is left out of both: it is measured by `npm run speed`.
- One computer, macOS only. Windows and Linux are not measured.
