# The server in Rust, measured

The server of Snowkite moved from TypeScript on Node to a program in Rust. This page compares the two, before and after, on the same made up data.

## What is worse than before

- **The Mac app.** 24 MB more to download and 67 MB more installed. It still holds Electron, with the Node inside it, and now ships the server's program (29 MB) beside it. The two sides are also not the same Snowkite: the default branch went from 2.7.1 to 2.14.3 in between, and its dictation engine alone is 35 MB.
- **What `npm run speed` shows of the page.** The size of what ships is called slower, 13.5 to 41.4 MB, the server's program being part of it. The page itself is a little worse: typing (p50 about 2 ms later), its processor (50.9 to 53.5 %), its start (426 to 437 ms), its memory (1416 to 1454 MB) and its longest pause (124.1 to 131.2 ms). All stay within the limits of that test, except the longest pause, which has none. The page is the newer one of 2.14.3; why it differs was not looked for.

## Figures

The tables are written from the result files in `scripts/bench/results/`. A test fails when the page and those files differ. MB means 1,048,576 bytes.

<!-- figures -->

### macOS, Apple silicon

Apple M4 Pro, 14 cores, darwin 27.2.0, Node 24.15.0, 2026-12-25, load of the computer 0.9 to 1.6. 3 rounds a side: each figure is the median, with the lowest and highest round.

| | Before (66f7d6e5, Node) | After (c6bcc33c, Rust) |
| --- | --- | --- |
| app download | 126.1 MB | 150.5 MB |
| app installed | 300.1 MB | 367.0 MB |
| start | 1606 ms (1564 to 1613) | 260 ms (258 to 301) |
| memory, idle | 354 MB (347 to 360) | 105 MB (104 to 105) |
| memory, 8 sessions writing | 355 MB (348 to 362) | 107 MB (106 to 107) |
| memory, highest while they write | 358 MB (351 to 365) | 109 MB (107 to 109) |
| processor while they write | 6.3 % (6.2 to 6.4) | 2.6 % |
| delay p50 | 4 ms | 1 ms |
| delay p95 | 15 ms (14 to 16) | 2 ms |
| lines received | 621 | 621 |

With the page in front of it (`npm run speed`, 3 rounds a side, against 66f7d6e5). The figures without "server" in their name are the page's, in Chrome:

| | Before | After | Result |
| --- | --- | --- | --- |
| typing p50 | 15.7 ms | 18 ms | ok |
| typing p95 | 24.6 ms | 27.9 ms | ok |
| longest pause | 124.1 ms | 131.2 ms | shown only |
| pauses over 50 ms | 5 | 5 | ok |
| processor | 50.9 % | 53.5 % | ok |
| memory | 1416 MB | 1454 MB | ok |
| start | 426 ms | 437 ms | ok |
| server start | 1563 ms | 260 ms | ok |
| server processor | 3 % | 1 % | ok |
| server memory | 361 MB | 113 MB | ok |
| delay p50 | 2 ms | 1 ms | shown only |
| delay p95 | 7 ms | 2 ms | shown only |
| size of what ships | 13.51 MB | 41.36 MB | slower |

### Linux, arm64, in a container

Apple M4 Pro, 14 cores, linux 7.2.12-orbstack-00394-gbecdd6130068, Node 24.24.0, 2026-12-25, load of the computer 0.2 to 1. 3 rounds a side: each figure is the median, with the lowest and highest round.

| | Before (66f7d6e5, Node) | After (c6bcc33c, Rust) |
| --- | --- | --- |
| server download | 331.0 MB | 31.4 MB |
| server installed | 1071.9 MB | 82.2 MB |
| start | 1713 ms (1682 to 1852) | 215 ms (212 to 236) |
| memory, idle | 159 MB (158 to 162) | 93 MB |
| memory, 8 sessions writing | 222 MB (217 to 231) | 94 MB |
| memory, highest while they write | 224 MB (219 to 234) | 95 MB (94 to 95) |
| processor while they write | 10.9 % (10.1 to 10.9) | 3.5 % |
| delay p50 | 7 ms | 1 ms |
| delay p95 | 25 ms (22 to 30) | 4 ms (3 to 6) |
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

## Dictation without Node

The dictation engine used to be Node packages run by the computer's Node. It is now `snowkite-dictation` with its two libraries. Sizes before and after that change, built on a Mac with Apple silicon on 2026-12-27:

| | Node packages | `snowkite-dictation` |
| --- | --- | --- |
| app, zip | 68.1 MB | 68.1 MB |
| app, dmg | 68.6 MB | 68.6 MB |
| app installed | 183.0 MB | 182.8 MB |
| server archive | 28.9 MB | 28.9 MB |

The packages do not shrink: the libraries weigh what the Node modules did. These are the native app's packages, not the Electron app of the tables above, so the two do not compare.

## What is measured

The server is measured from outside, by `scripts/bench/server-measures.ts`, with no page in front of it:

- **made up data**: 2,300 saved sessions, long conversations and pipeline runs, the same for both servers;
- **writing**: eight sessions each write the same number of steps, through a stand-in for Claude Code. A run is refused when the two servers did not send the same number of conversation lines to the second client;
- **start**: from starting the process to the link it prints once it listens;
- **memory**: the resident memory of the server's own process, after 15 seconds with nobody doing anything, then every half second while the sessions write (median and highest). The agents' processes are not counted;
- **processor**: of the server's process, while the sessions write. 100 % is one core;
- **delay**: from a session's tool call to a second client of the server receiving it;
- **each figure**: the median of three rounds, the two servers taken in turns.

The computer ran nothing else heavy meanwhile.

The sizes (`scripts/bench/ship-size.ts`):

- **app download, app installed**: the `.dmg` of the Mac app built on each side, and the `Snowkite.app` in it;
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
git worktree add ../snowkite-before 66f7d6e5
(cd ../snowkite-before && npm ci && npm run build)
npm ci && npm run build && node scripts/server.ts app
node scripts/bench/server-measures.ts --base ../snowkite-before --json scripts/bench/results/server-macos-arm64.json
```

The sizes of the app, built for this processor on both sides:

```bash
(cd ../snowkite-before && npm run app -- --arm64)
npm run app -- --arm64
node scripts/bench/ship-size.ts scripts/bench/results/size-macos-arm64.json \
  "base:app download=$(echo ../snowkite-before/release/*-arm64.dmg)" \
  "branch:app download=$(echo release/*-arm64.dmg)" \
  "base:app installed=../snowkite-before/release/mac-arm64/Snowkite.app" \
  "branch:app installed=release/mac-arm64/Snowkite.app"
```

With the page in front of the server (it needs Chrome):

```bash
npm run speed -- --base 66f7d6e5 --json scripts/bench/results/speed-macos-arm64.json
```

In a Linux container (it needs Docker and the network, and measures what is committed):

```bash
node scripts/bench/server-measures-linux.ts --base 66f7d6e5
```

Then write the tables again with `node scripts/bench/server-page.ts`.
