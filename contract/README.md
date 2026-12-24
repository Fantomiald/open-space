# Contract tests

Tests that start a server and talk to it from outside only: what it sends a page, and what it keeps on disk. They pass
on today's server and judge any server that takes its place, so they never import `server/`.

```bash
npm run build                                           # once: a new mod starts from the kit of the built page
npm run contract                                        # today's server, node server/index.ts
ATRIUM_SERVER_CMD=path/to/another-server npm run contract
```

The command is run by a shell from the repository. It must print its `/pair?secret=…` link once it listens, and it gets
nothing of your environment:

- a throwaway `HOME`, `OFFICE_DIR` (with a `settings.json` past the welcome) and `OFFICE_ROOTS`, removed afterwards
- free ports in `PORT`, `OFFICE_HOOKS_PORT` and `OFFICE_MODS_PORT`
- `CLAUDE_BIN`, the stand-in `fake-claude.ts`, and the fake Mac for the Mac apps
- a `PATH` with the folder of `node` and the system's own

`devices.test.ts` also sets `OFFICE_TAILSCALE`, the stand-in `fake-tailscale.ts`: a server must run the program it names
and no other. On a Mac that test runs the server in a `sandbox-exec` that cannot start a real Tailscale.

`npm run contract` is not part of `npm test`. It has not been tried on Windows, where the stand-in, a script that names
`node` on its first line, does not run as it is.

## The server in Rust

Every test here runs on `server-rs/` too, none left out:

```bash
npm run build
cargo test --manifest-path server-rs/Cargo.toml --test contract -- --ignored
```

### Where it differs

The Rust server is more careful than today's with some files, and `disk.test.ts` takes either:

- `trusted-folders.json` and a machine of `machines.json` keep a field the server does not know; today's drops it.
- A file it writes again is readable by the user's account only (0600): `accounts.json`, a mod's `mod.json`,
  `mods-seen.json`, `mods-trashed.json` and `secret`, which today's server leaves readable by the computer's other users.
- A file of the user's own it cannot read is moved aside, whole (`<name>.corrupt-<time>`), and said: today's does so for
  some, and leaves the others (`accounts.json`, `agents.json`, `triggers.json`, `teams.json`, a mod's files…) to be
  written over by the next save.
- While a `sessions.json`, `teams.json` or `mods-trashed.json` set aside is still there, it keeps what it can no longer
  name: the browser profiles of sessions, their pins and places in the list's sections, those of pipeline runs, and the
  variables of mods.
- It writes no `bin/playwright-filter.mjs`: the program is its own filter (`atrium-server playwright-filter`).
- A page is cut off past 8 MB still to read of what it did not ask for, or past 128 MB of answers it asked for. Today's
  counts both together and only when news arrives: it cuts a page still receiving long threads, and holds any amount
  for one that asks and does not read while nothing happens.

### The tests of the old server

Each test of `server/` and `shared/` is carried over to `server-rs/`, under its title:

```bash
node scripts/tests-carried.ts $(git ls-files 'server/*.test.ts' 'shared/*.test.ts')
```

These cannot apply there:

| Title | Why |
| --- | --- |
| asks npm for the pinned version, with no script and none of the user’s keys, and checks the program | npm is not called any more: the server downloads that version itself and runs nothing of it to install it |
| says plainly that npm is missing | npm is not needed any more |
| gives npm’s own words for another failure | npm is not called any more; a registry that refuses is said with its status |
| media requests reuse a process and preserve rapid command order and Unicode | nothing starts a media worker since its only caller, the Windows music player, was removed in 1.43.0 |
| crashes reject queued commands without replay, and the next request restarts | the same |
| a hung request times out; queued work is bounded and never replayed | the same |
| idle workers stop and restart lazily | the same |

## A data folder of today

`office/` is a made-up `OFFICE_DIR` with every kind of file the server keeps, older and broken shapes among them.
`disk.test.ts` starts the server on a copy of it, checks what a page is told, changes one thing of each, stops the server
and reads the files back: names, modes, values, and which unknown fields stay. It records what today's server does,
weaknesses included (`accounts.json` readable by all, a broken `teams.json` written over): a change there is a change of
what users' data goes through.

- Dates, folders and keys are blanks (`{{ago 2d}}`, `{{work}}`, `{{vapid}}`), filled at each run.
- Its bots make the server call Telegram: a proxy of the test refuses every call that leaves (`NODE_USE_ENV_PROXY`,
  `HTTPS_PROXY`), so a server under test must honour them. With a Node older than 22.21 these tests are skipped.

## There and back

`both-ways.test.ts` opens one data folder, with 2,300 made up sessions, with today's server, then with the server of
`ATRIUM_SERVER_CMD`, then with today's again, each making changes, and reads every file between two: nothing one wrote
may be lost by the other. It also kills each in the middle of its writes, and damages the files the other one reads.
Without `ATRIUM_SERVER_CMD` it is left out.

## The MCP tools

`mcp.test.ts` compares each caller's list of tools and each tool's answers with the files of `mcp/`, and fails on a tool
without both a call that works and one that is refused. When the server changes what it says on purpose:

```bash
ATRIUM_CONTRACT_RECORD=1 node --test contract/mcp.test.ts   # writes mcp/*.json again: read the diff
```

It needs `npm run build` (a mod starts from the kit of the build), `openssl` and Node 22.21 or later: the server is
given a Telegram of its own behind a proxy named in its environment, with a `gh` and an OpenCode first on its `PATH`.

## Writing one

```ts
const server = await start(t);                          // stopped and removed when the test ends
const page = await server.connect();                    // its first message is `hello`
const from = page.send({ t: 'create', options: { cwd: server.work } });
const { session } = await page.wait('session', {}, from);
```

- Wait for a message by its type and shape, never for a time. A wait that fails says what was heard and what the server
  printed.
- Compare through `server.stable(value)`, which replaces ids, dates, durations, folders and ports.
- `start(t, { prepare, env })` writes files into the folders before the server starts, or adds to its environment.
- `server.connect({ headers, query })` connects as another computer or a phone would.
- `server.restart()` stops the server and starts it again on the same folders; `restart('SIGKILL')` kills it.
- The stand-in does what the message asks: `ask permission`, `ask question`, `keep writing` (until interrupted),
  `your pid`; any other message is repeated, saying whether the conversation was resumed.
