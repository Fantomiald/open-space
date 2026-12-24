# The server in Rust, measured

The server of Atrium moved from TypeScript on Node to a program in Rust. This page compares the two, before and after, on the same made up data.

## Figures

The tables are written from the result files in `scripts/bench/results/`. A test fails when the page and those files differ. MB means 1,048,576 bytes.

<!-- figures -->

### macOS, Apple silicon

Apple M4 Pro, 14 cores, darwin 27.2.0, Node 24.15.0, 2026-12-24, load of the computer 3.2 to 10.2.

| | Before (66f7d6e5, Node) | After (5d8cf9e1, Rust) |
| --- | --- | --- |
| app download | 126.1 MB | 135.2 MB |
| app installed | 300.1 MB | 319.0 MB |
| start | 2092 ms | 440 ms |
| memory, idle | 356 MB | 104 MB |
| memory, 8 sessions writing | 357 MB | 107 MB |
| memory, highest while they write | 360 MB | 107 MB |
| processor while they write | 5.6 % | 3.5 % |
| delay p50 | 2 ms | 2 ms |
| delay p95 | 6 ms | 5 ms |
| lines received | 621 | 621 |

With the page in front of it (`npm run speed`, 3 rounds a side, against 66f7d6e5). The figures without "server" in their name are the page's, in Chrome:

| | Before | After | Result |
| --- | --- | --- | --- |
| typing p50 | 15.2 ms | 14.5 ms | ok |
| typing p95 | 25.9 ms | 22.7 ms | ok |
| longest pause | 140.9 ms | 139.7 ms | shown only |
| pauses over 50 ms | 5 | 5 | ok |
| processor | 47.2 % | 45.5 % | ok |
| memory | 1422 MB | 1422 MB | ok |
| start | 443 ms | 413 ms | ok |
| server start | 2069 ms | 424 ms | ok |
| server processor | 3.4 % | 2.3 % | ok |
| server memory | 361 MB | 110 MB | ok |
| delay p50 | 2 ms | 2 ms | shown only |
| delay p95 | 6 ms | 5 ms | shown only |
| size of what ships | 13.51 MB | 32.71 MB | slower |

### Linux, arm64, in a container

Apple M4 Pro, 14 cores, linux 7.2.12-orbstack-00394-gbecdd6130068, Node 24.24.0, 2026-12-24, load of the computer 1.2 to 5.1.

| | Before (66f7d6e5, Node) | After (630bec89, Rust) |
| --- | --- | --- |
| server download | 331.0 MB | 13.8 MB |
| server installed | 1071.9 MB | 32.6 MB |
| start | 3092 ms | 368 ms |
| memory, idle | 169 MB | 86 MB |
| memory, 8 sessions writing | 231 MB | 87 MB |
| memory, highest while they write | 233 MB | 87 MB |
| processor while they write | 8.4 % | 6.1 % |
| delay p50 | 3 ms | 4 ms |
| delay p95 | 12 ms | 18 ms |
| lines received | 621 | 621 |

<!-- /figures -->

In short:

- the Rust server starts sooner and holds less memory on both systems, idle and while the sessions write;
- the delay to a second client is a few milliseconds on both sides: no real gain, and in the Linux container the slowest twentieth was a little later with Rust;
- a computer without the app downloads and keeps far less;
- **the Mac app grows**: it still holds Electron, with the Node inside it, and now ships the server's program beside it.

`npm run speed` calls one figure slower, the size of what ships, for the same reason. A pull request that brings the Rust server accepts it with this line in its description:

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
- **each figure**: the median of three rounds, the two servers taken in turns.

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

Then write the tables again with `node scripts/bench/server-page.ts`.
