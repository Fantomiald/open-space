# The server in Rust, measured

The server of Atrium moved from TypeScript on Node to a program in Rust. This page compares the two, before and after, on the same made up data.

## What is worse than before

- **Delay in the Linux container.** A tool call reaches a second client in 10 to 11 ms (median), against 6 to 7 ms with Node, in every round of both runs. The slowest twentieth takes 30 to 38 ms against 27 to 28. macOS shows no such gap. **The cause is not known.**
- **The Mac app.** 24 MB more to download and 67 MB more installed. It still holds Electron, with the Node inside it, and now ships the server's program (29 MB) beside it. The two sides are also not the same Atrium: the default branch went from 2.7.1 to 2.14.3 in between, and its dictation engine alone is 35 MB.
- **What `npm run speed` shows of the page.** The size of what ships is called slower, 13.5 to 41.4 MB, the server's program being part of it. Typing (p50 about 2 ms later), the longest pause and the memory of the page are a little higher, within the limits of that test. The page is the newer one of 2.14.3; why it differs was not looked for.

## Figures

The tables are written from the result files in `scripts/bench/results/`. A test fails when the page and those files differ. MB means 1,048,576 bytes.

<!-- figures -->

### macOS, Apple silicon

Apple M4 Pro, 14 cores, darwin 27.2.0, Node 24.15.0, 2026-12-25, load of the computer 1.1 to 2.7. Two runs of 3 rounds a side: each figure is the median of the first run, then of the second, with the lowest and highest round of both. The first run was made at 188739be.

| | Before (66f7d6e5, Node) | After (bd362ab1, Rust) |
| --- | --- | --- |
| app download | 126.1 MB | 150.5 MB |
| app installed | 300.1 MB | 367.0 MB |
| start | 1578 / 1597 ms (1566 to 1985) | 360 / 358 ms (350 to 796) |
| memory, idle | 356 / 355 MB (353 to 360) | 105 / 106 MB (105 to 108) |
| memory, 8 sessions writing | 357 / 356 MB (354 to 361) | 108 / 111 MB (105 to 111) |
| memory, highest while they write | 360 / 362 MB (357 to 364) | 110 / 111 MB (109 to 112) |
| processor while they write | 6.1 / 6.4 % (3.3 to 6.5) | 5.5 / 5.7 % (5 to 5.7) |
| delay p50 | 5 / 4 ms (1 to 6) | 4 / 4 ms (3 to 4) |
| delay p95 | 16 / 17 ms (6 to 18) | 13 / 13 ms (10 to 16) |
| lines received | 621 | 621 |

With the page in front of it (`npm run speed`, 3 rounds a side, against 66f7d6e5, run twice: the first run, then the second). The figures without "server" in their name are the page's, in Chrome:

| | Before | After | Result |
| --- | --- | --- | --- |
| typing p50 | 16.2 ms | 17.8 / 18.1 ms | ok |
| typing p95 | 24.2 / 25.2 ms | 27.6 / 28.5 ms | ok |
| longest pause | 124.3 / 125.5 ms | 150.5 / 147.3 ms | shown only |
| pauses over 50 ms | 5 | 5 | ok |
| processor | 51.3 / 51.2 % | 53.6 / 53.9 % | ok |
| memory | 1415 / 1418 MB | 1455 MB | ok |
| start | 427 / 425 ms | 444 / 437 ms | ok |
| server start | 1574 / 1567 ms | 355 / 351 ms | ok |
| server processor | 3.1 / 2.8 % | 2.4 % | ok |
| server memory | 362 / 359 MB | 114 / 112 MB | ok |
| delay p50 | 2 ms | 2 ms | shown only |
| delay p95 | 9 / 8 ms | 9 / 10 ms | shown only |
| size of what ships | 13.51 MB | 41.36 MB | slower |

### Linux, arm64, in a container

Apple M4 Pro, 14 cores, linux 7.2.12-orbstack-00394-gbecdd6130068, Node 24.24.0, 2026-12-25, load of the computer 0.2 to 1. Two runs of 3 rounds a side: each figure is the median of the first run, then of the second, with the lowest and highest round of both. The first run was made at 188739be.

| | Before (66f7d6e5, Node) | After (bd362ab1, Rust) |
| --- | --- | --- |
| server download | 331.0 MB | 31.4 MB |
| server installed | 1071.9 MB | 82.2 MB |
| start | 1796 / 1716 ms (1704 to 2026) | 367 / 364 ms (358 to 430) |
| memory, idle | 164 / 162 MB (152 to 172) | 93 / 93 MB (93) |
| memory, 8 sessions writing | 232 / 229 MB (221 to 241) | 94 / 94 MB (94) |
| memory, highest while they write | 235 / 231 MB (223 to 243) | 95 / 95 MB (94 to 95) |
| processor while they write | 11.1 / 11 % (10.7 to 11.4) | 9.7 / 10.1 % (9.4 to 10.3) |
| delay p50 | 7 / 7 ms (6 to 7) | 11 / 10 ms (10 to 11) |
| delay p95 | 27 / 28 ms (23 to 35) | 38 / 30 ms (29 to 39) |
| lines received | 621 | 621 |

<!-- /figures -->

In short:

- the Rust server starts sooner and holds less memory on both systems, idle and while the sessions write;
- the delay to a second client is the same on macOS and a few milliseconds longer in the Linux container;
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
