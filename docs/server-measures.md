# The server in Rust, measured

The server of Atrium moved from TypeScript on Node to a program in Rust. This page compares the two, before and after, on the same made up data.

## What is worse than before

- **The Mac app.** 24 MB more to download and 67 MB more installed. It still holds Electron, with the Node inside it, and now ships the server's program (29 MB) beside it. The two sides are also not the same Atrium: the default branch went from 2.7.1 to 2.14.3 in between, and its dictation engine alone is 35 MB.
- **What `npm run speed` shows of the page.** The size of what ships is called slower, 13.5 to 41.4 MB, the server's program being part of it. The page itself is a little worse in both runs: typing (p50 about 2 ms later), its processor (50.1 to 52.2 %, then 50.9 to 53.5 %), its start (424 to 451 ms, then 426 to 437 ms), its memory (1395 to 1450 MB, then 1416 to 1454 MB) and its longest pause (130.1 to 148.2 ms, then 124.1 to 131.2 ms). All stay within the limits of that test, except the longest pause, which has none. The page is the newer one of 2.14.3; why it differs was not looked for.

## Figures

The tables are written from the result files in `scripts/bench/results/`. A test fails when the page and those files differ. MB means 1,048,576 bytes.

<!-- figures -->

### macOS, Apple silicon

Apple M4 Pro, 14 cores, darwin 27.2.0, Node 24.15.0, 2026-12-25, load of the computer 0.9 to 2.4. Two runs of 3 rounds a side: each figure is the median of the first run, then of the second, with the lowest and highest round of both.

| | Before (66f7d6e5, Node) | After (c6bcc33c, Rust) |
| --- | --- | --- |
| app download | 126.1 MB | 150.5 MB |
| app installed | 300.1 MB | 367.0 MB |
| start | 1591 / 1606 ms (1564 to 1758) | 267 / 260 ms (257 to 697) |
| memory, idle | 356 / 354 MB (347 to 360) | 105 / 105 MB (104 to 106) |
| memory, 8 sessions writing | 358 / 355 MB (348 to 362) | 106 / 107 MB (104 to 108) |
| memory, highest while they write | 361 / 358 MB (351 to 365) | 108 / 109 MB (107 to 110) |
| processor while they write | 6.3 / 6.3 % (5.1 to 6.4) | 2 / 2.6 % (1.9 to 2.6) |
| delay p50 | 3 / 4 ms (3 to 5) | 1 / 1 ms (1) |
| delay p95 | 15 / 15 ms (10 to 16) | 2 / 2 ms (2) |
| lines received | 621 | 621 |

With the page in front of it (`npm run speed`, 3 rounds a side, against 66f7d6e5, run twice: the first run, then the second). The figures without "server" in their name are the page's, in Chrome:

| | Before | After | Result |
| --- | --- | --- | --- |
| typing p50 | 15.9 / 15.7 ms | 17.9 / 18 ms | ok |
| typing p95 | 24 / 24.6 ms | 26.3 / 27.9 ms | ok |
| longest pause | 130.1 / 124.1 ms | 148.2 / 131.2 ms | shown only |
| pauses over 50 ms | 5 | 5 | ok |
| processor | 50.1 / 50.9 % | 52.2 / 53.5 % | ok |
| memory | 1395 / 1416 MB | 1450 / 1454 MB | ok |
| start | 424 / 426 ms | 451 / 437 ms | ok |
| server start | 1602 / 1563 ms | 263 / 260 ms | ok |
| server processor | 2.9 / 3 % | 1 % | ok |
| server memory | 364 / 361 MB | 112 / 113 MB | ok |
| delay p50 | 2 ms | 0 / 1 ms | shown only |
| delay p95 | 7 ms | 1 / 2 ms | shown only |
| size of what ships | 13.51 MB | 41.36 MB | slower |

### Linux, arm64, in a container

Apple M4 Pro, 14 cores, linux 7.2.12-orbstack-00394-gbecdd6130068, Node 24.24.0, 2026-12-25, load of the computer 0.1 to 1. Two runs of 3 rounds a side: each figure is the median of the first run, then of the second, with the lowest and highest round of both.

| | Before (66f7d6e5, Node) | After (c6bcc33c, Rust) |
| --- | --- | --- |
| server download | 331.0 MB | 31.4 MB |
| server installed | 1071.9 MB | 82.2 MB |
| start | 1809 / 1713 ms (1682 to 1883) | 215 / 215 ms (208 to 238) |
| memory, idle | 163 / 159 MB (158 to 173) | 93 / 93 MB (93) |
| memory, 8 sessions writing | 224 / 222 MB (203.5 to 231) | 94 / 94 MB (94) |
| memory, highest while they write | 232 / 224 MB (219 to 235) | 95 / 95 MB (94 to 95) |
| processor while they write | 11.3 / 10.9 % (10 to 11.6) | 3.5 / 3.5 % (3.5) |
| delay p50 | 7 / 7 ms (7 to 8) | 1 / 1 ms (1) |
| delay p95 | 26 / 25 ms (22 to 30) | 4 / 4 ms (3 to 6) |
| lines received | 621 | 621 |

<!-- /figures -->

In short:

- the Rust server starts sooner and holds less memory on both systems, idle and while the sessions write;
- it takes less processor while they write, and a tool call reaches a second client sooner;
- a computer without the app downloads and keeps far less, though the dictation engine (41 MB unpacked on Linux) is now part of it.

A pull request that brings the Rust server accepts the slower size with this line in its description:

```
Slower on purpose: size, the server is now a program of its own shipped beside the app
```

A loaded computer changes the start and the delay, and macOS keeps less of a process in memory when it runs short: compare the two columns of one table, not figures of two tables.

## What is measured

The server is measured from outside, by `scripts/bench/server-measures.ts`, with no page in front of it:

- **made up data**: 2,300 saved sessions, long conversations and pipeline runs, the same for both servers;
- **writing**: eight sessions each write the same number of steps, through a stand-in for Claude Code. A run is refused when the two servers did not send the same number of conversation lines to the second client;
- **start**: from starting the process to the link it prints once it listens;
- **memory**: the resident memory of the server's own process, after 15 seconds with nobody doing anything, then every half second while the sessions write (median and highest). The agents' processes are not counted;
- **processor**: of the server's process, while the sessions write. 100 % is one core;
- **delay**: from a session's tool call to a second client of the server receiving it;
- **each figure**: the median of three rounds, the two servers taken in turns. The whole measure is run twice, one run after the other, and both are shown.

The computer ran nothing else heavy meanwhile.

The sizes (`scripts/bench/ship-size.ts`):

- **app download, app installed**: the `.dmg` of the Mac app built on each side, and the `Atrium.app` in it;
- **server download**, for a computer without the app: before, the Node archive, the packages `npm ci` downloads and the sources; after, the archive of the server;
- **server installed**: before, Node and the folder after `npm ci` and `npm run build`; after, the archive unpacked.

## Not measured

- **Windows**: no figure. The pull request's runner builds and tests it, nothing is measured there.
- **x64**: the figures are from arm64 processors.
- **Real agents**: the stand-in writes at a steady pace. What Claude Code itself takes is the same on both sides and is not counted.

## Run it again

The older server is the last commit where it is TypeScript: `66f7d6e5`.

On a Mac, with both sides installed and built:

```bash
git worktree add ../atrium-before 66f7d6e5
(cd ../atrium-before && npm ci && npm run build)
npm ci && npm run build && node scripts/server.ts app
node scripts/bench/server-measures.ts --base ../atrium-before --json scripts/bench/results/server-macos-arm64.json
```

The sizes of the app, built for this processor on both sides:

```bash
(cd ../atrium-before && npm run app -- --arm64)
npm run app -- --arm64
node scripts/bench/ship-size.ts scripts/bench/results/size-macos-arm64.json \
  "base:app download=$(echo ../atrium-before/release/*-arm64.dmg)" \
  "branch:app download=$(echo release/*-arm64.dmg)" \
  "base:app installed=../atrium-before/release/mac-arm64/Atrium.app" \
  "branch:app installed=release/mac-arm64/Atrium.app"
```

With the page in front of the server (it needs Chrome):

```bash
npm run speed -- --base 66f7d6e5 --json scripts/bench/results/speed-macos-arm64.json
```

In a Linux container (it needs Docker and the network, and measures what is committed):

```bash
node scripts/bench/server-measures-linux.ts --base 66f7d6e5
```

The page shows two whole runs: rename the result files of the first one to `first-<name>.json` (`first-server-macos-arm64.json`, `first-server-linux-arm64.json`, `first-speed-macos-arm64.json`), then run the commands a second time.

Then write the tables again with `node scripts/bench/server-page.ts`.
