<p align="center"><img src="public/icon-192.png" width="88" alt=""></p>

<h1 align="center">Snowkite</h1>

<p align="center"><b>English</b> · <a href="README.fr.md">Français</a></p>

<p align="center"><b>The new standard for agentic coding.</b><br>The ADE to run a whole team of coding agents: sessions, pipelines, automations and dashboards in one app.</p>

<p align="center">
<a href="https://github.com/Fantomiald/snowkite/releases/latest"><img src="https://img.shields.io/github/v/release/Fantomiald/snowkite" alt="Latest release"></a>
<img src="https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-lightgrey" alt="macOS">
<img src="https://img.shields.io/badge/Windows-x64-blue" alt="Windows">
<img src="https://img.shields.io/badge/Linux-x64-lightgrey" alt="Linux">
<a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="MIT licence"></a>
</p>

<p align="center"><a href="https://snowkite.dev"><b>snowkite.dev</b></a> · <a href="#install"><b>Download</b></a> · <a href="#run-from-source">Run from source</a> · <a href="docs/guide/README.md">User guide</a> · <a href="CHANGELOG.md">Changelog</a> (in French)</p>

![Sessions sorted into sections on the left, a session at work in the middle, the changed files on the right](docs/images/sessions.png)

Snowkite is an agentic development environment. Agents run side by side, and the list shows at a glance which one is waiting for an answer. Tasks chain into pipelines, run on a schedule, and can be followed from a phone. Each session runs on the agent of your choice: Claude Code, Codex, Gemini, Kimi, OpenCode, some forty others that speak ACP, or a local model. Snowkite uses the agents already installed on the machine, with their own sign-in and settings. Nothing to migrate.

On a computer, Snowkite is a native app, written in Rust. A phone or a plain browser gets the same Snowkite as a web page.

## Sessions

- **Waiting sessions first.** The list shows the ones that need you first, in your own sections, with pins and tags.
- **No terminal needed.** Permissions and questions arrive as cards in the thread: Allow, Deny, Always this session, or one of the options.
- **Messages mid-turn.** A message sent while the agent works is read by Claude Code at its next step, or right away with Stop and send, which interrupts the turn. Another agent gets it when the turn ends. Screenshots paste, files drop in, dictation works, and `/` opens commands and skills.
- **Every change in view**: `+X −Y` in the header, a diff per file, the context gauge, sub-agents and their reports. Comment on lines of the diff and send all the comments to the session in one message.
- **A branch per session.** When another session already works in the folder, the new one starts in its own git worktree. When done, Merge or Open a PR.
- **A browser per session**, driven by Playwright and shown live. One click inside it unblocks an agent stuck on a login.
- **Filed on their own.** Rules set tags and sections from the repository, the title, the branch or the state of the pull request.
- **While you were away.** After two hours without you, Snowkite opens on what needs you, what failed and what is done.
- **In the notch of your Mac.** It shows who is working, who is done and who waits for you. Allow, answer or start a session from there. Without a notch, on Windows and Linux too, it is a small pill.
- **Swarm.** One page shows your pipelines, your sessions and their sub-agents live. A click opens the conversation without leaving the view, and names can be hidden to share it.
- Cmd+K searches everything.

![A permission card in the thread: the command, the agent's reason for it, and Allow, Deny, Always this session](docs/images/thread.png)

## Pipelines

A chef and a crew of agents on one task, for example a dev, a reviewer and a QA tester. The canvas shows who waits for whom.

- Each agent starts when the previous ones say OK, after a manual go, or when a pull request is opened, green or merged.
- A KO sends the work back to the right agent with a note, or stops the pipeline and sends an alert.
- A step can be a script, such as your tests or a push: Snowkite runs it itself, with no agent and no tokens. If it fails, its output goes to the agent linked to it.
- An agent can recruit others during a run, when you allow it: it splits the work and picks how many it takes, and what comes next waits for all of them.
- Each agent of a pipeline can run on a different model or coding agent.
- Agents talk in one group thread and tag each other. Questions and reports land in one place.

![A pipeline on its canvas: a chef, then dev, review and QA, and a pause before the PR waiting for a go](docs/images/pipelines.png)

## Agents and models

No agent is required over another: one that is ready is enough, and Settings > Accounts sets the default. Claude Code runs through its own CLI, with your skills, plugins and `CLAUDE.md`. The others run over the [Agent Client Protocol](https://agentclientprotocol.com) (ACP). You pick the agent in the launcher, in a session's settings menu, on a trigger or on a pipeline step, and can change it mid-session: the next one receives what was said before.

Thoughts, plans, diffs, commands and permissions show the same way for all of them. Any of them can go back to an earlier message or be copied, and Codex, Gemini, Kimi, Grok and Copilot can have several accounts. What only Claude Code has (effort, Remote Control, `/btw`...) is hidden for the others.

**Who takes over at a limit**: put your Claude accounts, your agents and your API keys in one order, for example Claude, then Codex, then your second Claude. When one hits its limit, Snowkite asks before moving its sessions, or does it on its own if you choose so, and they can go back once the limit resets. An API key, paid per use, only takes over if you turn it on.

**Shared memory**: Claude, Codex and Gemini follow the same rules and keep the same notes on a project. Turn it on in Settings > Memory, where each note can be read, corrected and deleted.

**Hand a task to another agent**: "have Codex review it", and the session passes the work or a review to the other agent, on that agent's own subscription, then reads its report.

**Images**: ask for an illustration or a logo, and the session has Codex, Gemini or OpenCode draw it, then shows it in the thread. Off by default, in Settings > Accounts.

| Agent | What Snowkite runs | Sign in |
|---|---|---|
| Claude Code | your `claude` | from Snowkite, or `claude` in a terminal |
| Codex | the `codex-acp` adapter over your `codex` | `codex login` |
| Gemini | `agy acp` | `agy acp --login` |
| Kimi | `kimi acp` | `kimi`, then `/login` |
| OpenCode | `opencode acp` | `opencode auth login` (its free models need none) |
| Any you add | its ACP command | from its own program |

**Another agent**: Settings > Accounts > Add lists some forty agents from the [ACP registry](https://agentclientprotocol.com) (Cursor, GitHub Copilot, Goose, Grok Build, Qwen Code, Cline, Droid, Kiro, Mistral Vibe...). One already on your computer is added in a click; for the others Snowkite shows the command that installs it, and never downloads anything itself. An agent that is not listed is added by its ACP command, under the name you give it. You can add as many as you want.

Words at the start like `NAME=value` are environment variables for that command. Nothing is expanded and no shell runs: a pipe or a `;` is refused. An agent needs its own key (`OPENAI_API_KEY`, `GEMINI_API_KEY`...), and Snowkite does not hand your shell's variables over by default: list their names in `OFFICE_ENV_PASSTHROUGH` (see [Good to know](#good-to-know)).

**Usage windows**: next to Claude's, the usage meter shows an agent's own windows (Codex: 5 hours and the week) when it reports them, with the same rings and details, and the context gauge of a session on that agent lists them. Codex's come from its own session files and from ACP's `quota/status`; Gemini's and Grok's are shown too. Kimi and OpenCode report none, so nothing is shown for them.

**Other agents' usage**: Settings > Usage and costs shows Claude Code's figures, read from its own history on this computer (including what ran outside Snowkite). A second block, "Other agents", covers only the sessions run in Snowkite on Codex, OpenCode and the others, from the tokens each agent reports. The cost is the one it gives, or an estimate at list prices (more than 300 models are priced), and a trigger's dollar ceiling applies to it too. A dash means the agent or the price is unknown. Snowkite keeps it in its own small file for 90 days; a Codex or OpenCode run in a terminal is not in it.

**Local models**: add an Ollama or LM Studio account (Settings > Accounts) to run Claude Code on a model of your computer: no key, no budget, and the session costs nothing. The model needs a large context: Claude Code alone sends tens of thousands of tokens, and a smaller context gives an empty answer with no error (with Ollama, set `OLLAMA_CONTEXT_LENGTH` to 64000 or more and pick a model that has it). Or use an agent that drives them itself: OpenCode with its own config, or one you add by its ACP command.

## Automations

A trigger starts a session or a pipeline unattended, on a schedule (cron) or when its webhook is called.

- A run is a regular session, open to replies and resumable like any other.
- Each trigger has its own bounds: what it may do without asking, a ceiling in dollars and minutes, the keys it may use.
- A script can run first and start the agent only when there is something to do, or be the whole run. Only you write these commands, never a session or a bot.
- "Run now" serves as a test. From Telegram, Discord or Slack, runs can be approved, answered or started.

![The Automations page: six triggers with their latest runs, one opened with its next start and history](docs/images/automations.png)

## Mods and dashboards

A request like "a mod that shows my App Store reviews with a reply ready for each" is enough: the session codes a small window with the numbers that matter. It stays open, pops out into its own window, or pins to a dashboard. A mod is a plain HTML page that a script or a session keeps up to date.

![A dashboard: sales, reviews, uptime and deploys on a grid](docs/images/dashboards.png)

## MCP server

Every session gets the `open-space` MCP server, which hands it control of Snowkite itself.

- **Agents that organize their own work.** A session starts other sessions, creates and fires automations, codes mods, lays out dashboards and files it all into a section.
- **A look you ask for.** Describe a theme and the session puts it on. It can also set your wallpaper and the banner.
- **External access**, opt-in: an address to add with `claude mcp add`, to follow sessions from another tool, message them or answer their questions.
- **Hard limits.** None of these tools reaches keys, allowed folders or security settings, and every call goes through the session's permissions. A shell command you allow runs with your account's rights.

## Keys and `os-secret`

The agent gets a key's name, never its value. It uses keys through `os-secret`, a command placed on every session's `PATH`. A command it runs with a key can read that key, so prefer keys with limited rights.

- **Asked for when needed.** `os-secret ask STRIPE_KEY` opens a box in the thread. The pasted value applies to the session, the project or everywhere, and a whole `.env` block or `.p8` file pastes in one go.
- **Used without being handed over.** `os-secret run` has Snowkite run the command with the key as an environment variable, and masks its value in the output. `os-secret env` writes it to a git-ignored `.env`, `os-secret type` types it into the browser's password field.
- **Stored encrypted** by the macOS Keychain or the Windows account. A saved key only goes to allowed projects, otherwise a card asks for approval.

## On a phone

A QR code links the phone through Tailscale. The phone opens Snowkite as a web page that fits in one column, with notifications, so a permission can be answered from the couch.

<p align="center"><img src="docs/images/mobile.png" width="720" alt="The session list and a thread with a question card, on a phone"></p>

## On another computer

Sessions can run on a second computer, a VPS, a Mac mini or the office PC, and be followed from yours. They go on when your computer is closed. Each computer runs Snowkite, Tailscale connects them, and keys and accounts stay on each one. [Set up a machine, step by step](docs/guide/machines.md).

## Install

Requires **at least one coding agent, installed and signed in**: [Claude Code](https://code.claude.com/docs), Codex, Gemini, Kimi, OpenCode or [another one](#agents-and-models). On first launch, Snowkite shows the ones it finds and gives the command to install or sign in to the others.

**Mac**: the `.dmg` from the [latest release](https://github.com/Fantomiald/snowkite/releases/latest) (`arm64` for Apple Silicon, `x64` for Intel), dragged into Applications. Signed and notarized, the app updates itself.

**Windows**: the `Setup-<version>-x64.exe` installer from the [latest release](https://github.com/Fantomiald/snowkite/releases/latest). It isn't signed yet: if SmartScreen shows a warning, **More info** then **Run anyway**.

**Windows, with your projects in WSL**: at its first launch, the app asks where your projects are: pick your distribution, and that is all. If you already use Snowkite on Windows, change it in **Settings > Folders and notes**. The app installs [the server alone](docs/guide/server.md) of its own version in the distribution, in `~/.local/share/snowkite`, and runs it instead of the one of Windows: sessions, agents, git and folders are those of Linux, with the `PATH` of your shell. A Snowkite already running there, as a service for example, is joined and left running; keep that one up to date yourself. Saved keys are sealed by your Windows account.

**Linux** (x64, Debian 12, Ubuntu 22.04 or later): from 3.2.0 on, the AppImage or the `.deb` of the [latest release](https://github.com/Fantomiald/snowkite/releases/latest). The AppImage (`chmod +x`, then open it) updates itself when `curl` is installed and its folder can be written; the `.deb` does not, install the next one over it. On another chip, or for an earlier version, [build it](#build-the-app).

**Server alone** (Linux, or a Mac without the app; no Node to install): the `snowkite-server-<version>-<linux|macos>-<x64|arm64>.tar.gz` of the [latest release](https://github.com/Fantomiald/snowkite/releases/latest). Unpack it, run `./snowkite-server`, and open the link it prints. [The server alone](docs/guide/server.md) covers the service, updates, going back, and moving an install made with npm. Codex, a session's browser and your own scripts that call `node` [run on your own Node](docs/guide/server.md#what-still-needs-nodejs). The Mac archive isn't signed: downloaded with a browser, allow it once in System Settings > Privacy & Security.

Closing the window keeps sessions running (on Windows and Linux, Snowkite stays in the tray). Quitting the app stops them, and they resume at the next launch.

The app carries its own server, and no Node.js: what needs it, Codex, a session's browser and the iOS simulator, [uses the one of your computer](docs/guide/server.md#what-still-needs-nodejs). If a Snowkite already runs on the port (`npm start`), the window joins it and leaves it running when you quit.

### What differs between systems

| | macOS | Windows | Linux |
|---|---|---|---|
| Updates itself | yes | yes | the AppImage, not the `.deb` |
| claude.ai pages (published artifacts, sign-in) | inside the app | inside the app, sign-in popups in your browser | in your browser |
| [Mods](docs/guide/mods.md) | yes | built, not yet tried on a real PC | with WebKitGTK 4.1, on X11 or XWayland |
| [Saved keys](docs/guide/secrets.md) | Keychain | your Windows account | your keyring; without one, memory only |
| [Mac apps](docs/guide/sessions.md) | macOS 15 or later | no | no |

**Linux, Wayland and mods**: a mod is a web page, and it cannot be drawn inside a Wayland window. On a Wayland desktop that has XWayland, Snowkite draws its whole window through X11, so mods work. Without X11, the mods panel says so and the rest works. Linux has been tried in containers, not yet on a real desktop.

**The window and the web page** show the same screens, with the same words. What differs, and why, is listed in [docs/native/parity.md](docs/native/parity.md).

### Run from source

Requires Node.js 22.18 or later, Git, and Rust 1.91 or later ([rustup](https://rustup.rs)) to build the server, 1.99 or later for the native window (`npm run app`, `app:dev`). Node only builds the page and runs these commands: the server does not use it. The first build, `npm run check` and `npm test` included, also downloads the speech libraries of the dictation, some 10 MB, from [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)'s releases on GitHub.

```bash
git clone https://github.com/Fantomiald/snowkite.git
cd snowkite
npm ci --ignore-scripts
npm start
```

The server opens **http://127.0.0.1:4848** with a one-time "Allow a browser" link. The interface comes in English and French.

### Build the app

Each system builds its own app.

- **macOS**: the Xcode command line tools (`xcode-select --install`).
- **Windows**: the Visual Studio C++ build tools.
- **Linux** (Debian, Ubuntu): `sudo apt-get install -y build-essential curl libgtk-3-dev libwebkit2gtk-4.1-dev`

In the cloned folder:

```bash
npm ci
npm run app
```

The packages are in `release/native/`: a `.dmg` and a `.zip` on macOS (signed ad hoc, so the first launch is a right click then **Open**), an installer on Windows, a `.deb` and an AppImage on Linux. To run the app without packing it, `npm run app:dev` (quit the installed Snowkite first).

## Security

- The server only listens on `127.0.0.1` and refuses any browser without its cookie. A phone gets in only once linked.
- Sessions only work in allowed folders. A folder whose settings run code (hooks, MCP servers) waits for approval before it starts.
- Shell secrets are never passed to sessions, and the server calls no online service, except Telegram, Discord or Slack, push notifications and `gh`, `glab` or `gt` once turned on. It also connects to a machine you have linked, over Tailscale.

## Good to know

- The [user guide](docs/guide/README.md) covers sessions, the server alone, another computer, automations, Telegram, Discord and Slack, secrets, the MCP server and mods.
- Contributing: the server is in `server/`, the web page (phones and browsers) in `src/`, the window in `native/` ([how a screen is written](native/README.md#how-a-screen-is-written)). A change seen on both sides is written twice, in `src/` and `native/`, and its words come from `src/i18n` (then `node native/tools/convert-words.ts`).
- A few helpers need Claude Code: automatic tags and titles, and the agent behind a chat bot. Without it they stay off, and the rest works.
- Snowkite drives Claude Code through `claude -p` in stream-json mode, partly undocumented, and the others over ACP. A newer version of an agent may break a feature: [issues](https://github.com/Fantomiald/snowkite/issues) are the place to report it.
- The changelog, code comments and internal docs ([ARCHITECTURE.md](docs/ARCHITECTURE.md), [DESIGN.md](docs/DESIGN.md), [CLAUDE.md](CLAUDE.md)) are partly in French.

<details>
<summary><b>Environment variables</b></summary>

| Variable | Purpose | Default |
|---|---|---|
| `OFFICE_ROOTS` | Allowed folders, separated by `:` (`;` on Windows). Replaces the ones chosen in the app | from onboarding |
| `OFFICE_DIR` | Data folder | `~/.open-space` |
| `PORT` | Server port | `4848` |
| `OFFICE_MAX_LIVE` | Sessions alive at once. Set, it wins over Settings > Sessions (3 to 40), where 2 places are kept for the sessions you open | `12` |
| `OFFICE_SEAT_WAIT_MINUTES` | How long a run waits for a free place before it fails | `120` |
| `OFFICE_IDLE_MINUTES` | After this, an idle session releases its process | `30` |
| `OFFICE_ENV_PASSTHROUGH` | Extra variables from your shell to pass to sessions and to external agents (an agent's API key, for example) | none |

</details>

<details>
<summary><b>Develop</b></summary>

| Command | |
|---|---|
| `npm run dev` | server + Vite with hot reload (http://localhost:5174) |
| `npm run check` | types, and Clippy on the Rust server ([`server/`](server/README.md)) and on `native/` |
| `npm run lint` | [Biome](https://biomejs.dev), rustfmt and Clippy |
| `npm test` | tests (`node:test`, `cargo test`, `contract/`). Without [Rust](https://rustup.rs) these three say so and check the rest |
| `npm run speed` | the speed of the checkout against its base, as measured on every pull request ([how to read it](docs/DESIGN.md#9-vérifier), in French) |
| `npm run app:dev` | the native app from the repo, a debug build |
| `npm run app` | the app of this computer, packed in `release/native/`. The `app` commands build the server and the window, so they need [Rust](https://rustup.rs) |
| `npm run app:win` | a Windows installer (`app:win:arm64` for ARM64), outside Windows with [cargo-xwin](https://github.com/rust-cross/cargo-xwin) |
| `npm run app:publish` | signed, notarized, uploaded to a draft GitHub release. From a Mac it builds for both Mac processors and Windows (`rustup target add x86_64-apple-darwin x86_64-pc-windows-msvc`, `cargo install cargo-xwin`; cargo-xwin also needs `brew install llvm` and `rustup component add llvm-tools`) |

Without Rust, `check`, `lint` and `test` say so and skip the Rust parts. How it works inside: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Rules for changing the code: [CLAUDE.md](CLAUDE.md).

</details>

## Credits

- Fonts [Geist](https://vercel.com/font), [Inter](https://rsms.me/inter/), [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (OFL), icons [Lucide](https://lucide.dev) (ISC).
- Snowkite is not an Anthropic product. Claude and Claude Code are trademarks of Anthropic, and the other agents' names belong to their owners.

MIT licence, by [Fantomiald](https://github.com/Fantomiald).
