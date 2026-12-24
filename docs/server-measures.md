# The server in Rust, measured

The server of Atrium moved from TypeScript on Node to a program in Rust. This page compares the two, before and after, on the same made up data.

## Figures

The tables are written from the result files in `scripts/bench/results/`. A test fails when the page and those files differ. MB means 1,048,576 bytes.

<!-- figures -->
<!-- /figures -->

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
(cd ../atrium-before && npm ci && npm run build && npm run app)
npm ci && npm run build && node scripts/server.ts app
node scripts/bench/server-measures.ts --base ../atrium-before --json scripts/bench/results/server-macos-arm64.json
```

The sizes of the app, after `npm run app` on both sides:

```bash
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
