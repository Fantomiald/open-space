# Contract tests

Tests that start a server and talk to it from outside only: what it sends a page, and what it keeps on disk. They never
import the server's code.

```bash
npm run contract                                        # builds the page and server/, then runs them on it
SNOWKITE_SERVER_CMD=path/to/another-server npm run contract
```

The command is run by a shell from the repository. It must print its `/pair?secret=…` link once it listens, and it gets
nothing of your environment:

- a throwaway `HOME`, `OFFICE_DIR` (with a `settings.json` past the welcome) and `OFFICE_ROOTS`, removed afterwards
- free ports in `PORT`, `OFFICE_HOOKS_PORT` and `OFFICE_MODS_PORT`, from 20000 to 25999, each reserved by the port 6000
  higher so that no other test file is given it
- `CLAUDE_BIN`, the stand-in `fake-claude.ts`, and the fake Mac for the Mac apps
- a `PATH` with the folder of `node` and the system's own

`devices.test.ts` also sets `OFFICE_TAILSCALE`, the stand-in `fake-tailscale.ts`: a server must run the program it names
and no other. On a Mac that test runs the server in a `sandbox-exec` that cannot start a real Tailscale.

`npm test` runs them too, with Node 22.21 or later. Not on Windows, where CI runs them by itself after the build. In PowerShell:

```powershell
npm run build
cargo build --manifest-path server/Cargo.toml --locked
$env:SNOWKITE_SERVER_CMD = "$PWD\server\target\debug\snowkite-server.exe"
node --test "contract/**/*.test.ts"
```

Windows runs no script by the node its first line names: `stand-in.ts` gives the server a `.cmd` for each stand-in, and
lays the one of Claude Code out as npm does. There a few tests are skipped by name, with why: those that type the commands
of a POSIX shell in a terminal, and the pull request tools, whose `gh` can only be a `gh.exe`. A server is killed, not asked
to end, so the harness gives it the time to save first.

## Where the server differs from the TypeScript one it replaced

It is more careful with some files, and `disk.test.ts` takes either:

- `trusted-folders.json` and a machine of `machines.json` keep a field the server does not know; the old one dropped it.
- A file it writes again is readable by the user's account only (0600): `accounts.json`, a mod's `mod.json`,
  `mods-seen.json`, `mods-trashed.json` and `secret`, which the old one left readable by the computer's other users.
- A file of the user's own it cannot read is moved aside, whole (`<name>.corrupt-<time>`), and said: the old one did so for
  some, and left the others (`accounts.json`, `agents.json`, `triggers.json`, `teams.json`, a mod's files…) to be
  written over by the next save.
- While a `sessions.json`, `teams.json` or `mods-trashed.json` set aside is still there, it keeps what it can no longer
  name: the browser profiles of sessions, their pins and places in the list's sections, those of pipeline runs, and the
  variables of mods.
- It writes no `bin/playwright-filter.mjs`: the program is its own filter (`snowkite-server playwright-filter`).
- A page is cut off past 8 MB still to read of what it did not ask for, or past 128 MB of answers it asked for. The old one
  counted both together and only when news arrived: it cut a page still receiving long threads, and held any amount
  for one that asked and did not read while nothing happened.

## A data folder of today

`FILES` of `office-data.ts` is a made-up `OFFICE_DIR` with every kind of file the server keeps, older and broken shapes
among them, each with why it is there. `disk.test.ts` starts the server on it, checks what a page is told, changes one thing of each, stops the server
and reads the files back: names, modes, values, and which unknown fields stay. It records what today's server does,
weaknesses included (`accounts.json` readable by all, a broken `teams.json` written over): a change there is a change of
what users' data goes through.

- Dates, folders and keys are blanks (`{{ago 2d}}`, `{{work}}`, `{{vapid}}`), filled at each run.
- Its bots make the server call Telegram: a proxy of the test refuses every call that leaves (`NODE_USE_ENV_PROXY`,
  `HTTPS_PROXY`), so a server under test must honour them. With a Node older than 22.21 these tests are skipped.

## There and back

`both-ways.test.ts` tries what a data folder goes through when the version of Snowkite changes. With
`SNOWKITE_OLD_SERVER_CMD`, the server of a version before the one in Rust, it opens one folder, with 2,300 made up
sessions, with the old server, then this one, then the old one again, each making changes, and reads every file between
two: nothing one wrote may be lost by the other. It also kills each in the middle of its writes. Without it those are left
out; the others damage the files this server reads.

```bash
git worktree add ../snowkite-2.14 <the last tag before the server in Rust> && npm ci --prefix ../snowkite-2.14 && npm run build --prefix ../snowkite-2.14
SNOWKITE_OLD_SERVER_CMD="node $(cd ../snowkite-2.14 && pwd)/server/index.ts" npm run contract
```

## The MCP tools

`mcp.test.ts` compares each caller's list of tools and each tool's answers with the files of `mcp/`, and fails on a tool
without both a call that works and one that is refused. When the server changes what it says on purpose:

```bash
SNOWKITE_CONTRACT_RECORD=1 node --test contract/mcp.test.ts   # writes mcp/*.json again: read the diff
```

It needs `npm run build` (a mod starts from the kit of the build), `openssl` and Node 22.21 or later: the server is
given a Telegram of its own behind a proxy named in its environment, with a `gh` and an OpenCode first on its `PATH`.

## The big files

GitHub folds them in a pull request (`.gitattributes`): `samples/*.jsonl` are made-up messages (`node contract/samples.ts` writes them again), `mcp/*.json` what the MCP tools list and answer (the command above), `../server/fixtures/*.json*` cleaned outputs of the agents, recorded by hand, but `device-rules.json` (`SNOWKITE_RECORD=1 cargo test --manifest-path server/Cargo.toml device_rules`), and `../server/shared/src/automation/cron-runs.json`, the next runs of 260 cron expressions as `shared/cron.ts` gives them.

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
