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

![Sessions grouped by what they need on the left, a session at work in the middle, the files it changed on the right](docs/images/sessions.png)

An agentic development environment: run a dozen agents side by side, see at a glance which one needs you, chain them into pipelines, put them on a schedule, and follow it all from your phone. It runs the `claude` already installed on your machine, so your skills, plugins, `CLAUDE.md` and settings work as they do in the terminal. Nothing to migrate.

## Sessions

- **Who needs you comes first.** The list groups sessions by state: waiting on you, working, ready. Sort them by project or into your own sections, with tags.
- **Answer without a terminal.** Permissions and Claude's questions show as cards in the thread: Allow, Deny, Always this session, or pick an option.
- **Write while it works.** Your message joins the running turn. Paste a screenshot, drop a file, dictate, type `/` for a command or a skill.
- **See what changed**: `+X −Y` in the header, each file with its diff, the context gauge, the sub-agents and their reports.
- **A branch per session.** When another session already works in the folder, the new one starts in its own git worktree. When it's done: Merge, or Open a PR.
- **A browser per session**, driven through Playwright and shown live. Click in it when the agent is stuck on a login.
- **Give a key without showing it.** A box opens in the thread, you paste the value, the agent only ever sees its name.
- Several Claude accounts or API keys, with a switch when one hits its limit. Codex and Gemini can take a task or a review. Cmd+K searches everything.

![A permission card in the thread: the command, why the agent wants it, and Allow, Deny, Always this session](docs/images/thread.png)

## Pipelines
- **Hand a task to Codex, Gemini, Kimi or OpenCode**: "have Codex review it", and the session passes the work or a review to the other agent, on its own subscription (Settings > External agents). A session can also run on one of them from the start.
- **Bring your own agent**: any agent that speaks ACP fits the Custom agent slot (Settings > External agents): type its command, for example `goose acp`, `copilot --acp --stdio` or `qwen --acp`. Its own API key (`OPENAI_API_KEY`...) is not passed on by default: list its name in `OFFICE_ENV_PASSTHROUGH`.
- **Local models**: add an Ollama or LM Studio account (Settings > Accounts, no key, no cost) to run Claude Code on a model of your computer, or use an agent that drives them itself (OpenCode with its own config, or the Custom agent).

A chef and up to 12 agents on one task: a dev, a reviewer, a QA tester… You draw who waits for whom on a canvas.

- Each agent starts when the ones before it say OK, after your go, or when a pull request is opened, green or merged.
- A KO sends the work back to the right agent with a note, or stops everything and tells you.
- The agents talk in one group thread and tag each other. Their questions and reports reach you in one place.

![A pipeline on its canvas: a chef, then dev, review and QA, and a pause for your go before the PR](docs/images/pipelines.png)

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

A trigger starts a session or a pipeline on its own: on a schedule (cron) or when something calls its webhook.

- Runs are normal sessions: you answer and resume them like the others.
- You set what it may do without asking, a ceiling in dollars and minutes, and the keys it can use.
- "Run now" to test it. From Telegram, approve, reply or start a run.

![The Automations page: six triggers with their latest runs, one opened with its next start and history](docs/images/automations.png)

## Mods and dashboards

Ask a session for "a mod that shows my App Store reviews with a reply ready for each": it codes a small window with the numbers you care about. Keep it open, pop it out, or pin it on a dashboard. Mods are plain HTML pages that a script or a session refreshes.

![A dashboard: sales, reviews, uptime and deploys on a grid](docs/images/dashboards.png)

## On your phone

Link your phone through Tailscale with a QR code: the same app in one column, with notifications. Answer a permission from the couch.

<p align="center"><img src="docs/images/mobile.png" width="720" alt="The session list and a thread with a question card, on a phone"></p>

## Install

You need **Claude Code installed and signed in** ([docs](https://code.claude.com/docs)).

**Mac**: download the `.dmg` from the [latest release](https://github.com/Fantomiald/open-space/releases/latest) (`arm64` for Apple Silicon, `x64` for Intel), drag the app into Applications. Signed, notarized, updates itself.

**Windows**: download the `Setup-<version>-x64.exe` installer from the [latest release](https://github.com/Fantomiald/open-space/releases/latest) and run it. It isn't signed yet: if SmartScreen warns, **More info** then **Run anyway**.

Closing the window keeps your sessions running. Quitting stops them, and they resume at the next launch.

### Run from source

Node.js 22.18 or later, and Git.

```bash
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci --ignore-scripts
npm start
```

It opens **http://127.0.0.1:4848** along with a one-time "Allow a browser" link. The interface is in English or French.

## Security

- The server only listens on `127.0.0.1` and refuses any browser without its cookie. A phone only gets in once linked.
- Sessions only work in the folders you chose. A folder whose settings run code (hooks, MCP servers) only starts with your agreement.
- Your shell secrets aren't passed to sessions, and the server makes no call to the internet (except Telegram, push notifications and `gh`, once you turn them on).

## Good to know

- The [user guide](docs/guide/README.md) covers sessions, automations, Telegram, secrets, the MCP server and mods.
- It relies on `claude -p` in stream-json mode, partly undocumented: a newer Claude Code may break something. [Open an issue](https://github.com/Fantomiald/open-space/issues) if it does.
- The changelog, code comments and internal docs ([ARCHITECTURE.md](docs/ARCHITECTURE.md), [DESIGN.md](docs/DESIGN.md), [CLAUDE.md](CLAUDE.md)) are partly in French.

<details>
<summary><b>Environment variables</b></summary>

| Variable | Purpose | Default |
|---|---|---|
| `OFFICE_ROOTS` | Allowed folders, separated by `:` (`;` on Windows). Replaces the ones chosen in the app | from onboarding |
| `OFFICE_DIR` | Where your data lives | `~/.open-space` |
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

- Started from [bureau-des-agents](https://github.com/devlikemasta/bureau-des-agents) (MIT). Server, protocol and interface were rewritten since. The original copyright stays in [LICENSE](LICENSE).
- Fonts [Geist](https://vercel.com/font), [Inter](https://rsms.me/inter/), [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (OFL), icons [Lucide](https://lucide.dev) (ISC).
- Not an Anthropic product. Claude and Claude Code are trademarks of Anthropic.

MIT licence, by [Fantomiald](https://github.com/Fantomiald).
