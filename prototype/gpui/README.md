# A native window for Atrium (prototype)

A small window written in Rust with [GPUI](https://www.gpui.rs) and [GPUI Kit](https://github.com/longbridge/gpui-kit), on the same server as the browser page: the list of sessions, one conversation in Markdown, the message box and one mod. It exists to compare a native screen with the React one. Nothing of Atrium itself changes, and the app does not ship it.

What is not drawing is in [prototype/core](../core), shared with the same window drawn with [Rune](../rune).

The result of the comparison is in [docs/REPORT.md](docs/REPORT.md). Tried on macOS only.

## Build

Node 22.18 or newer and a recent stable Rust (tried with 1.100). Xcode is not needed: the shaders are compiled when the program starts.

```sh
cd prototype/gpui
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
```

## Run

It runs against a throwaway Atrium with made up data, never against the one you work in (port 4848 is refused). From the root of the repository:

```sh
npm ci && npm run build
node prototype/gpui/bench/serve.ts        # 2300 sessions and a demo mod; Ctrl+C removes everything
```

`serve.ts 200` makes fewer sessions (130 or more). It prints a pair link. In another terminal:

```sh
cd prototype/gpui
ATRIUM_PAIR='<the pair link>' cargo run --release
```

The link is read from the environment only, and only a server of this computer is accepted (`127.0.0.1` or `localhost`). Enter sends, Shift+Enter makes a new line. When the server stops, a line at the top says so, and the window connects again once it is back. Cmd+Q quits.

## A picture of the window

For when the screen cannot be looked at (locked, or a remote shell): the window stays hidden and is written to a PNG after a few seconds (3 by default), then the program quits. The mod's web view is not in it.

```sh
ATRIUM_PAIR='<the pair link>' cargo run --release --features shot -- --shot window.png --after 3
```

`--part <name>` shows one piece alone instead of the window: `graph`, `terminal`, `picture` or `diff`, all empty for now.

## The bench

One script measures the React screen, this window and [the Rune one](../rune) with the same scenario, one after the other, each on a throwaway Atrium with 2,300 made up sessions: 100 keys typed with nothing going on, then 150 keys while 8 sessions write. macOS, with Google Chrome installed. It builds the page and the native programs itself, so only `npm ci` is needed first. From the root of the repository:

```sh
npm ci
node prototype/gpui/bench/compare.ts --minutes 1 --runs 3 --json results.json
```

About 20 minutes, with no window shown. Nothing of yours is read or written, and everything it starts is stopped and removed, after Ctrl+C too. Close what keeps the machine busy first: the load at the start of each run is in the results.

| Option | |
| --- | --- |
| `--minutes <n>` | how long the 8 sessions write in each run (1) |
| `--runs <n>` | how many runs of each screen, the summary is their median (3) |
| `--only react`, `gpui` or `rune` | one screen alone |
| `--json <file>` | where to write every figure |
| `--display` | the GPUI window on screen, timed to the frame it presents; the Rune one is left out |

The `gpui-picture` and `rune-picture` columns are runs where each frame is also rendered and read back: they add the work of the graphics card, and of reading the picture, that the other runs leave out.

Rune draws nothing in a window that is not on screen and has no call to draw one by hand, so its side has no window: the app runs on Rune's headless runtime, on a graphics device, stepped 60 times a second. What that leaves inside and outside its figures is in [notes/bench.md](../notes/bench.md).

`--display` puts the window in front for the whole run, so the screen must be unlocked (it refuses otherwise) and you should not use the computer meanwhile. It changes the GPUI window only: the React screen stays a headless Chrome at 60 Hz, so the two cannot be compared with it. It is for reading the native figures on a real screen:

```sh
node prototype/gpui/bench/compare.ts --display --only gpui --runs 1
```

The bench's own tests:

```sh
node --test 'prototype/gpui/bench/*.test.ts'
npx tsc --noEmit -p prototype/gpui/bench
cargo test --features bench --manifest-path prototype/gpui/Cargo.toml
cargo test --manifest-path prototype/rune/Cargo.toml
```

The figures of the report are in [docs/measures](docs/measures): `runs-1min.json` (three runs of one minute), `run-10min.json` (one run of ten minutes), `size.json` and `react-three-columns.json`.
