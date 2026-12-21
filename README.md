<p align="center"><img src="public/icon-192.png" width="88" alt=""></p>

<h1 align="center">Atrium</h1>

<p align="center"><b>English</b> · <a href="README.fr.md">Français</a></p>

<p align="center"><b>Agentic coding, at full power.</b><br>The ADE to run a whole team of coding agents: sessions, pipelines, automations and dashboards in one app.</p>

<p align="center">
<a href="https://github.com/Fantomiald/open-space/releases/latest"><img src="https://img.shields.io/github/v/release/Fantomiald/open-space" alt="Latest release"></a>
<img src="https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-lightgrey" alt="macOS">
<img src="https://img.shields.io/badge/Windows-x64-blue" alt="Windows">
<a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="MIT licence"></a>
</p>

<p align="center"><a href="#install"><b>Download</b></a> · <a href="#run-from-source">Run from source</a> · <a href="docs/guide/README.md">User guide</a> · <a href="CHANGELOG.md">Changelog</a> (in French)</p>

![Sessions sorted into sections on the left, a session at work in the middle, the changed files on the right](docs/images/sessions.png)

Atrium is an agentic development environment. Agents run side by side, and the list shows at a glance which one is waiting for an answer. Tasks chain into pipelines, run on a schedule, and can be followed from a phone. Atrium runs the `claude` already installed on the machine, so skills, plugins, `CLAUDE.md` and settings apply exactly as in the terminal. Nothing to migrate.

## Sessions

- **Waiting sessions first.** The list shows the ones that need you first, in your own sections, with pins and tags.
- **No terminal needed.** Permissions and Claude's questions arrive as cards in the thread: Allow, Deny, Always this session, or one of the options.
- **Messages mid-turn.** A message sent while the agent works joins the running turn. Screenshots paste, files drop in, dictation works, and `/` opens commands and skills.
- **Every change in view**: `+X −Y` in the header, a diff per file, the context gauge, sub-agents and their reports.
- **A branch per session.** When another session already works in the folder, the new one starts in its own git worktree. When done, Merge or Open a PR.
- **A browser per session**, driven by Playwright and shown live. One click inside it unblocks an agent stuck on a login.
- Several Claude accounts or API keys, with a switch when one hits its limit. Codex and Gemini can take a task or a review. Cmd+K searches everything.

![A permission card in the thread: the command, the agent's reason for it, and Allow, Deny, Always this session](docs/images/thread.png)

## Pipelines
- **Hand a task to Codex, Gemini, Kimi or OpenCode**: "have Codex review it", and the session passes the work or a review to the other agent, on its own subscription (Settings > External agents). A session can also run on one of them from the start.
- **Bring your own agent**: any agent that speaks ACP fits the Custom agent slot (Settings > External agents): type its command, for example `goose acp`, `copilot --acp --stdio` or `qwen --acp`. Its own API key (`OPENAI_API_KEY`...) is not passed on by default: list its name in `OFFICE_ENV_PASSTHROUGH`.
- **Local models**: add an Ollama or LM Studio account (Settings > Accounts, no key, no cost) to run Claude Code on a model of your computer, or use an agent that drives them itself (OpenCode with its own config, or the Custom agent).

A chef and a crew of agents on one task, for example a dev, a reviewer and a QA tester. The canvas shows who waits for whom.

- Each agent starts when the previous ones say OK, after a manual go, or when a pull request is opened, green or merged.
- A KO sends the work back to the right agent with a note, or stops the pipeline and sends an alert.
- Agents talk in one group thread and tag each other. Questions and reports land in one place.

![A pipeline on its canvas: a chef, then dev, review and QA, and a pause before the PR waiting for a go](docs/images/pipelines.png)

## Agents and models

Claude Code comes first, and it is what every session runs on unless you pick another agent. Atrium also drives other coding agents over the [Agent Client Protocol](https://agentclientprotocol.com) (ACP): in the launcher's Agent field, in a session's settings menu, or as the agent of a trigger or of a pipeline step. Their thoughts, plans, diffs, commands, models and cost show in the thread like Claude's do. What only Claude Code does (effort, Remote Control, accounts, /btw, roles...) is hidden for the others.

| Agent | What Atrium runs | Sign in |
|---|---|---|
| Codex | the `codex-acp` adapter over your `codex` | `codex login` |
| Gemini | `agy acp` | `agy acp --login` |
| Kimi | `kimi acp` | `kimi`, then `/login` |
| OpenCode | `opencode acp` | `opencode auth login` (its free models need none) |
| Custom | the command you type in Settings > External agents | whatever that command needs |

**Another agent**: type its ACP command in the Custom slot and give it a name (the name is what shows everywhere). A few that speak ACP:

- `goose acp`
- `copilot --acp --stdio`
- `qwen --acp`
- `cline --acp`
- `gemini --acp`

Words at the start like `NAME=value` are environment variables for that command. Nothing is expanded and no shell runs: a pipe or a `;` is refused. An agent needs its own key (`OPENAI_API_KEY`, `GEMINI_API_KEY`...), and Atrium does not hand your shell's variables over by default: list their names in `OFFICE_ENV_PASSTHROUGH` (see [Good to know](#good-to-know)). Settings > External agents also sets the default agent, and Atrium starts without Claude Code when at least one agent is ready.

**Usage windows**: next to Claude's, the header's usage meter shows an agent's own windows (Codex: 5 hours and the week) when it reports them, with the same rings and details, and the context gauge of a session on that agent lists them. Codex's come from its own session files and from ACP's `quota/status`; Gemini, Kimi and OpenCode report none, so nothing is shown for them.

**Other agents' usage**: Settings > Usage and costs shows Claude Code's figures, read from its own history on this computer (including what ran outside Atrium). A second block, "Other agents", covers only the sessions run in Atrium on Codex, OpenCode and the others, from what each agent reports (tokens and cost when it tells them, a dash otherwise: there is no price table for them). Atrium keeps it in its own small file for 90 days; a Codex or OpenCode run in a terminal is not in it.

**Local models**: add an Ollama or LM Studio account (Settings > Accounts) to run Claude Code on a model of your computer: no key, no budget, and the session costs nothing. The model needs a large context: Claude Code alone sends tens of thousands of tokens, and a smaller context gives an empty answer with no error (with Ollama, set `OLLAMA_CONTEXT_LENGTH` to 64000 or more and pick a model that has it). Or use an agent that drives them itself: OpenCode with its own config, or the Custom slot.

## Automations

A trigger starts a session or a pipeline unattended, on a schedule (cron) or when its webhook is called.

- A run is a regular session, open to replies and resumable like any other.
- Each trigger has its own bounds: what it may do without asking, a ceiling in dollars and minutes, the keys it may use.
- "Run now" serves as a test. From Telegram, runs can be approved, answered or started.

![The Automations page: six triggers with their latest runs, one opened with its next start and history](docs/images/automations.png)

## Mods and dashboards

A request like "a mod that shows my App Store reviews with a reply ready for each" is enough: the session codes a small window with the numbers that matter. It stays open, pops out into its own window, or pins to a dashboard. A mod is a plain HTML page that a script or a session keeps up to date.

![A dashboard: sales, reviews, uptime and deploys on a grid](docs/images/dashboards.png)

## MCP server

Every session gets the `open-space` MCP server, which hands it control of Atrium itself.

- **Agents that organize their own work.** A session starts other sessions, creates and fires automations, codes mods, lays out dashboards and files it all into a section.
- **External access**, opt-in: an address to add with `claude mcp add`, to follow sessions from another tool, message them or answer their questions.
- **Hard limits.** No tool reaches keys, allowed folders or security settings, and every call goes through Claude Code's permissions.

## Keys and `os-secret`

The agent never sees a key's value, only its name. It uses keys through `os-secret`, a command placed on every session's `PATH`.

- **Asked for when needed.** `os-secret ask STRIPE_KEY` opens a box in the thread. The pasted value applies to the session, the project or everywhere, and a whole `.env` block or `.p8` file pastes in one go.
- **Used without being read.** `os-secret run` runs a command with the key as an environment variable and masks its value in the output. `os-secret env` writes it to a git-ignored `.env`, `os-secret type` types it into the browser's password field.
- **Stored encrypted** by the macOS Keychain or the Windows account. A saved key only goes to allowed projects, otherwise a card asks for approval.

## On a phone

A QR code links the phone through Tailscale. The same app fits in one column, with notifications, so a permission can be answered from the couch.

<p align="center"><img src="docs/images/mobile.png" width="720" alt="The session list and a thread with a question card, on a phone"></p>

## Install

Requires **Claude Code, installed and signed in** ([docs](https://code.claude.com/docs)).

**Mac**: the `.dmg` from the [latest release](https://github.com/Fantomiald/open-space/releases/latest) (`arm64` for Apple Silicon, `x64` for Intel), dragged into Applications. Signed and notarized, the app updates itself.

**Windows**: the `Setup-<version>-x64.exe` installer from the [latest release](https://github.com/Fantomiald/open-space/releases/latest). It isn't signed yet: if SmartScreen shows a warning, **More info** then **Run anyway**.

Closing the window keeps sessions running. Quitting the app stops them, and they resume at the next launch.

### Run from source

Requires Node.js 22.18 or later, and Git.

```bash
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci --ignore-scripts
npm start
```

The server opens **http://127.0.0.1:4848** with a one-time "Allow a browser" link. The interface comes in English and French.

## Security

- The server only listens on `127.0.0.1` and refuses any browser without its cookie. A phone gets in only once linked.
- Sessions only work in allowed folders. A folder whose settings run code (hooks, MCP servers) waits for approval before it starts.
- Shell secrets are never passed to sessions, and the server calls no online service, except Telegram, push notifications and `gh` once turned on.

## Good to know

- The [user guide](docs/guide/README.md) covers sessions, automations, Telegram, secrets, the MCP server and mods.
- Atrium relies on `claude -p` in stream-json mode, partly undocumented. A newer Claude Code may break a feature: [issues](https://github.com/Fantomiald/open-space/issues) are the place to report it.
- The changelog, code comments and internal docs ([ARCHITECTURE.md](docs/ARCHITECTURE.md), [DESIGN.md](docs/DESIGN.md), [CLAUDE.md](CLAUDE.md)) are partly in French.

<details>
<summary><b>Environment variables</b></summary>

| Variable | Purpose | Default |
|---|---|---|
| `OFFICE_ROOTS` | Allowed folders, separated by `:` (`;` on Windows). Replaces the ones chosen in the app | from onboarding |
| `OFFICE_DIR` | Data folder | `~/.open-space` |
| `PORT` | Server port | `4848` |
| `OFFICE_MAX_LIVE` | Sessions running at the same time | `12` |
| `OFFICE_SEAT_WAIT_MINUTES` | How long a run waits for a free place before it fails | `120` |
| `OFFICE_IDLE_MINUTES` | After this, an idle session releases its process | `30` |
| `OFFICE_ENV_PASSTHROUGH` | Extra variables from your shell to pass to sessions and to external agents (an agent's API key, for example) | none |

</details>

<details>
<summary><b>Develop</b></summary>

| Command | |
|---|---|
| `npm run dev` | server + Vite with hot reload (http://localhost:5174) |
| `npm run check` | types |
| `npm run lint` | [Biome](https://biomejs.dev) |
| `npm test` | tests (`node:test`) |
| `npm run app:dev` | the desktop app from the repo |
| `npm run app` | a `.dmg` signed ad hoc |
| `npm run app:win` | a Windows installer in `release/` (`app:win:arm64` for ARM64) |
| `npm run app:publish` | signed, notarized, uploaded to a draft GitHub release |

How it works inside: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Rules for changing the code: [CLAUDE.md](CLAUDE.md).

</details>

## Credits

- Fonts [Geist](https://vercel.com/font), [Inter](https://rsms.me/inter/), [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (OFL), icons [Lucide](https://lucide.dev) (ISC).
- Atrium is not an Anthropic product. Claude and Claude Code are trademarks of Anthropic.

MIT licence, by [Fantomiald](https://github.com/Fantomiald).
