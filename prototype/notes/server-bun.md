# Today's server run by Bun

The server of `main`, unchanged, under Bun 1.5.0 (the npm package `bun`, in `prototype/server/bun/node_modules`, nothing
installed for the whole computer). macOS on Apple Silicon only: Linux and Windows were not tried. "Tried" means run;
"read" means taken from code or documentation and not run.

## The answer

Bun runs today's server, and packs it as one program that works from an empty folder. It does not save space: what ships
is 18 MB bigger than Node with the same server, and 28 MB bigger to download. It takes about 25 MB less memory. Delay is
the same. So as a way to shrink the install it is not worth it; as a way to drop "install Node first" for a server
without Electron it works, at the price of the four changes below. This is about the server alone: the Mac app ships
Electron, which was not compared.

## Figures

`node prototype/server/measure.ts --server node --server bun`, 200 made up sessions, 8 writing for 20 s, median of 3
runs, MB of 1024 x 1024. The computer was busy (load 11 to 41), so the start times are rough: 0.5 to 1.5 s on both.

| | node | bun |
|---|---|---|
| size with what must ship, MB | 127.1 | 145.3 |
| the same, gzipped, MB | 40.9 | 69.4 |
| start to first answer, ms | 861 | 816 |
| memory idle, MB | 130 | 104 |
| memory with 8 sessions writing (peak), MB | 134 | 116 |
| output to client p50, ms | 1 | 1 |
| output to client p95, ms | 3 | 5 |
| lines timed a run | 184 | 168 |

- What ships for Node: the `node` program (about 120 MB) and, in 14 MB, the server bundled by Vite as for the app, the
  pages, node-pty for this platform and the Codex adapter.
- What ships for Bun: one program of 148 MB, the pages (9 MB) and the Codex adapter (2 MB).
- Memory is the server process alone (the footprint `top` shows), not the agents it starts.

## Tests (tried)

| run of the server tests | passed | failed | skipped |
|---|---|---|---|
| Node, `node --test` | 1880 | 0 | 2 |
| Bun, `bun test`, no `node` on the PATH | 1873 | 7 | 2 |
| Bun, `bun test --isolate --timeout 20000`, no `node` | 1878 | 2 | 2 |
| the same with the `node` of the packed folder (`npm run test:server`) | 1880 | 0 | 2 |

The 7 failures of the plain run:

- 4 expect French and get English: `bun test` runs all files in one process, so one file's language stays for the next.
  `--isolate` removes them.
- 1 waits 5.2 s, past Bun's default limit of 5 s per test (Node has none).
- 2 start the Playwright filter with the command `node`, which was not there.

The whole `npm test` (the pages' tests too) was run on Node only.

## What breaks (tried)

- **node-pty 1.1.0: broken.** It loads and a tab opens, then nothing is ever shown: the read fails with `EAGAIN`, and
  the exit code of a shell that ends with 3 comes back as 0. Bun has a pseudo-terminal of its own: `pty.ts` puts it in
  node-pty's shape (35 lines). With it, a terminal works in the server, from source and packed; size, exit code, resize,
  Ctrl+C, a 200,000 character paste and kill are tested.
- **ws: nothing seen.** Bun puts its own code in place of `ws`. Ping and pong, the size limit of a message, what waits
  for a client that does not read (`bufferedAmount`) and `terminate` behave as on Node.
- **Hooks:** the webhook port and the mods port answer as on Node, and the tests of the triggers pass. No real webhook
  was fired at the packed program.
- **External agents:** their tests pass with stand-ins. The Codex adapter answered its first request (`initialize`); no
  conversation was held, which needs an account. The Windows media helper was not tried.

## Changes the server would need

No file of `server/` is changed: `build.ts` and `preload.ts` make these from outside.

1. `terminal.ts`: under Bun, take the terminal from `Bun.spawn` (`pty.ts`) and not from node-pty.
2. `index.ts`: in a packed program the code has no folder on disk: `ROOT` is `path.dirname(process.execPath)`.
3. `index.ts`, `agentTools`: `process.execPath` is the server itself, running it starts a second server. The Codex
   adapter is given the `node` beside the program.
4. The command `node` asked by name (`browser.ts`, around a Playwright server): the folder of the program goes last on
   the PATH (`packed.ts`), so a computer with Node keeps its own.

`build.ts` stops when the two lines it replaces in `index.ts` have changed.

## Node for the Codex adapter and Playwright

The packed program is Bun posing as Node: started with `BUN_BE_BUN=1` it is the `bun` command again. The folder holds a
three line script named `node` that does that. Nothing more ships, and Node is not needed.

Tried through that script: the Codex adapter's `initialize`, with a `codex` that is itself a `#!/usr/bin/env node`
script; Playwright's MCP server (25 tools, a page opened and read in a headless browser).

Not covered: a user's MCP settings that say `npx` (most Playwright ones do). The folder has no `npx`.

### Three traps, all closed by flags

- A packed program obeys, by default, the `bunfig.toml` and `.env` of the folder it starts in: a `preload` line there
  **ran the folder's code**. The server must never do that for a folder it was not told to trust. Closed at build time
  (`autoloadBunfig`, `autoloadDotenv`) and on the `node` script (`--config=/dev/null --no-env-file`), with a test.
- Run as `node`, Bun **downloads a package it does not find**, without a word: a first try fetched 384 MB of Codex.
  Closed with `--no-install`.
- `BUN_BE_BUN` would be inherited by what a script starts, and turn any other program made with Bun into the `bun`
  command. The script's first lines remove it.

`preload.ts` (the server from source) has none of these flags: it is for a try, not to ship.

## Time and work

- Time: about 5 minutes to the server answering, about 10 to a working terminal and a packed program, about 25 in all
  with the tests, the adapter, Playwright and the figures.
- Failed builds: none. Corrections: the long paste test first typed before the shell left line mode; a first version of
  the measure read memory in a way that stopped its own client and showed 400 ms of delay; the two first traps above.
- Lines written: about 400, of which 160 are `measure.ts` and 130 are tests.
- Bun gave: TypeScript run as it is, `ws`, a test runner that reads `node:test`, a pseudo-terminal, the compiler to one
  program.
- Built here: the terminal in node-pty's shape, the build of the shipped folders, the `node` script.
- Missing: a smaller result. `--minify` was not tried (the runtime is most of the size: read).

## Not tried

Linux, Windows (Bun's terminal there, `.cmd` shims), signing and notarising the program, the Mac app's own features (the
keys vault, updates), a long run of several hours, a real agent.

## Again

```
npm ci && npm run build                      # at the root: dependencies and pages
cd prototype/server/bun && npm ci
npm run build                                # out/node and out/bun
npm test && npm run test:server
cd ../../.. && node prototype/server/measure.ts --server node --server bun
```

`measure.ts --server <program>` measures any other server that keeps the contract written at its top.
