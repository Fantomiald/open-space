# Speed and size of the native window

How the native window is measured beside today's app. **The full measures come later.** The figures below are from one short run that shows the tool works: nothing is concluded from them.

## Run it

On macOS, after `npm ci`, with Rust and Chrome installed:

```sh
npm run speed -- --native --base <commit of today's app>                                  # 3 rounds of 10 minutes each, over an hour
npm run speed -- --native --base <commit of today's app> --rounds 1 --minutes 1 --json figures.json  # the short run
```

It builds both sides, measures them in turns, packages both apps with `npm run app` and weighs them. Each figure is the median of the rounds with the range seen, what is worse in the native window first. "No clear difference" means the two ranges overlap. Nothing is judged, and the exit code only says whether it could measure.

`npm run speed` without `--native` is the page against its base, as before.

## The short run

`npm run speed -- --native --base 66f7d6e5 --rounds 1 --minutes 1`, 24 December 2026: Apple M4 Pro (14 cores, 24 GB), macOS 27.2.1, other builds running on the computer. **One round of one minute**, so no range.

| Figure | Page (today's app) | Native window | |
|---|---|---|---|
| typing p50 | 14.3 ms | 19.2 ms | worse |
| typing p95 | 20.7 ms | 28.9 ms | worse |
| start | 830 ms | 1264 ms | worse |
| longest pause | 147.6 ms | 35.7 ms | better |
| pauses over 50 ms | 22 | 0 | better |
| processor | 44.7 % | 35.1 % | better |
| memory | 828 MB | 346 MB | better |
| download, dmg | 126.1 MB | 78.5 MB | better |
| download, zip (updates) | 125.6 MB | 78.1 MB | better |
| installed | 306.4 MB | 222.5 MB | better |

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
