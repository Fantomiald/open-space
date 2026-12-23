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
