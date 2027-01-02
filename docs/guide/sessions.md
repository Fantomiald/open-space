# Sessions and their lifecycle

[Français](sessions.fr.md) · [Guide index](README.md)

Each session is one process of its agent (`claude -p` for Claude Code, an ACP command for the others). This page explains when that process runs, when it stops, and what counts toward the limit.

## States

| State | What it means |
|---|---|
| `starting` | The process is starting. |
| `work` | Claude is working on a turn. |
| `perm` | Claude waits for you: a permission, a question or a key. |
| `wait` | Nothing runs: the turn is over, or the session has not started yet. It is your turn. A session whose process was released stays in `wait`. |
| `done` | The `claude` process ended by itself, cleanly. |
| `closed` | You closed it. It can be resumed. |
| `error` | The process died abnormally, or could not start. |

## Where a session starts

In the launcher, the button beside the folder says where the session works. **On your files**: it edits them directly. **In a separate copy**: it gets its own branch, in a worktree, and your files don't change. The last line of the menu (**From main**) says what the copy starts from:

- a **branch**, of this computer or of the remote. With GitHub or GitLab on in the settings, it is fetched first, so the session starts from its latest commits;
- an **existing worktree** that no session uses. If you made it yourself, it stays as it is once the session is off;
- a **pull request**, by its title, number or address. The session works on its branch and its pushes go back to it. When it comes from a fork, its hooks and MCP servers do not run, and your `.env` files, the dependencies and the setup script are left out;
- an **issue**, which gives the session its first message and names its branch.

The project's setup script (**Settings > Worktrees**) runs while the session already works. An icon turns on its branch, at the top of the session, until the end, and the thread says how it went.

## Interrupt, Rest, Switch off

The session menu offers three ways to stop.

- **Interrupt** stops the current turn. The session stays open and keeps its process. The MCP tool `stop_session` and the Telegram `/stop` command do the same.
- **Rest** puts the session to sleep. Its agent stops, and the session no longer takes a slot. Its next message starts the process again on the same conversation. Turning Remote Control on also brings it back. The MCP tool `rest_session` does the same.
- **Switch off** removes the session from Snowkite. Its keys are dropped. If it has its own branch, you choose to merge, keep or discard it. Its folder stays when it holds files git ignores that are only there (a changed `.env`, a local database), unless you delete everything. You can pick it up again from **Resume**: it comes back with its name, and with its whole thread for 30 days. Claude Code's own transcript is not touched.

If the session started background work (sub-agents, background tasks, scheduled wake-ups), Rest asks first: what they started stops with them.

Interrupt also keeps your queued messages: they stay above the field, and leave when you click **Send** or write again. The same goes after a turn that failed (an API outage, for example).

## Writing while the agent works

- **Send** (Enter): Claude reads your message at its next step and goes on. It stays above the field until then, and you can take it back.
- **Stop and send**, beside the messages that wait: the turn stops and they leave at once. ⌘⇧Enter (Ctrl+Shift+Enter elsewhere) does it straight from the field.

An agent that cannot read a message on the way (Codex, Gemini…) gets the message at the end of the turn.

In an empty field, the up arrow brings back your last messages, and the down arrow returns.

## Answering a request

- **Deny and say why** sends your reason to the agent with the refusal.
- **Always this session** also holds after a rest or a restart. The list is in the ⋯ menu of the session, **Always allowed**: the bin takes a rule back.

## Resuming a conversation

Under the field of a new session, **Resume** lists the conversations of the folder, or of all your folders with **Everywhere**. Those of Claude Code and Codex started in a terminal are there too.

## When Snowkite stops

A session cut while it worked, by a stop, an update or a crash, goes on by itself at the next launch. Its agent is told, and checks where it was before doing anything again. An automation run keeps what is left of its cap.

It waits for your message instead, in error in the list, if it was cut more than 24 h ago, if it was already resumed 3 times without finishing a turn, or if you turned off **Settings > Sessions > Resume interrupted work**.

## The limit on active sessions

**Settings > Sessions > Live sessions** says how many sessions may be alive at once: 3 to 40, `12` by default. Every live `claude` process counts, including a session in `wait` that is only waiting for your next message. The change applies at once, with no restart. Lowering it stops no session: new ones wait, or are refused, until enough have ended.

When the `OFFICE_MAX_LIVE` variable is set, it wins: the page shows its number and cannot change it.

**2 places are kept for the sessions you open.** Automation runs and pipeline agents start only while 2 places would stay free after them, so at `12` they share 10. Your own sessions may take every place.

Count about 500 MB of memory for a live session with its helper processes, and several times that while it builds. The page warns when the number you chose would take more than half of this computer's memory.

When a new session needs a process and the limit is reached, Snowkite releases the live session that has been waiting the longest. It never releases a session that is working, asking you something, or keeping its process (see below). If none can be released, the new session does not start: "Too many sessions at work (12 at most): none is waiting, to make room. Stop one."

An automation's run or a pipeline agent, which nobody is there to start again, waits its turn instead: the Automations panel shows the run "waiting for a place (10/10)", the pipeline's room says which agent waits, and **Settings > Sessions** names everyone waiting. A sleeping run or agent that gets a message from its pipeline, or news of a pull request, waits the same way before it wakes: the message is kept and sent then. It starts as soon as a place frees up (a session that ends its turn and can be released, a session put to rest, a run that ends), oldest first. After `OFFICE_SEAT_WAIT_MINUTES` (default `120`), it fails and a notification gives the reason.

A released session keeps its place and its conversation. Its next message starts a new process.

## Idle release

A session in `wait` releases its process after `OFFICE_IDLE_MINUTES` (default `30`). It resumes with the next message. If it has a scheduled wake-up, the timer runs from that wake-up instead.

## What keeps a process alive

A session is not released, by the idle timer or to make room, while any of these is true:

- a sub-agent is still running;
- a background task is still running;
- Remote Control is on;
- a scheduled wake-up is pending: a `/loop` wake-up (between 1 minute and 1 hour) or a recurring cron job created by Claude (kept for 7 days).

These sessions count toward the limit for as long as they run. With **Settings > Claude Code > Remote Control** on, new sessions start without Remote Control when fewer than 2 slots would remain free. Their button still turns it on.

## Several open sessions

**Settings > Appearance > Layout** chooses between **Windows** (default), side by side, and **Tabs**. On a narrow screen, one session shows at a time.

In tabs:

- A click in the list opens a preview tab, in italics: the next one takes its place. A double-click, a message or an answer keeps it.
- Closing a tab does not stop its session. The clock in the bar reopens the last ones closed.
- Tabs follow the sections of the list. A click on a section's name folds it. Those with no room are behind **+N**.
- A right click moves a tab, sends it to another window or closes several. You can also drag it, even the tab of a page such as Pipelines, to put between two sessions. Ctrl/Cmd+click opens it in a new window.
- From the keyboard: the arrows go from tab to tab, Enter opens, Delete closes (fn+⌫ on a Mac).

The same settings can close quiet tabs after a day or a week: those of a session at rest that needs nothing from you and has no unsent message.

**Settings > General > Go through the answers in a row** opens the next session waiting for you once you have answered, unless you are typing.

## The terminal

**Settings > General > Terminal** chooses where a session's terminal opens (Ctrl/Cmd+Alt+T, the palette, the terminal button of the session):

- **In a window** (default): a terminal window of your computer, as before.
- **In Snowkite**: a drawer at the bottom of the session's window.

On Windows, the **Shell** row (cmd, PowerShell, Git Bash) applies to both.

In the drawer, each tab is a real shell in the session's folder (its worktree for an isolated session). A session has up to 8 tabs. The shells keep running when you hide the drawer or reload the page, and the recent output comes back. They end when you close their tab or forget the session. The shell gets your environment without Claude's own login variables.

Keys typed in the terminal go to the shell (Escape, Ctrl+K and so on), except Ctrl/Cmd+Alt+T.

Shell code blocks in Claude's replies have a **Run** button next to Copy. A click pastes the command into the session's integrated terminal without running it; Shift+click runs it. It always uses the integrated terminal, whatever the setting. Copy stays, for another machine. On a shell that would run pasted lines one by one (cmd), a multi-line block is pasted as one line.

## Mac apps

On a Mac with macOS 15 or later, a session on Claude can use the apps of your Mac: open one, see its window, click, type and scroll in it. It all happens in the background: the app's window leaves your screen while the agent uses it, then goes back to its place, your mouse and keyboard stay yours, and you follow the agent in the tab. It is off by default.

### Turn it on

Open the session's **Mac apps** tab and click **Turn on for this session**. The tab is offered for the sessions you opened yourself, on Claude, in a trusted folder: not for the runs of a trigger or a pipeline, nor for a session started by another agent. The agent gets the tools with your next message, on the same conversation. A session with a sub-agent, a background task or Remote Control gets them once that is over.

The first time, the tab shows what is missing:

1. **The driver.** Click **Install** to download [Cua Driver](https://github.com/trycua/cua) (MIT licence, 14 MB) from GitHub, into `~/.open-space/computer`. Snowkite checks the program before it starts it.
2. **Screen Recording**, so that the agent can see the windows.
3. **Accessibility**, so that it can click and type. macOS 27.0 to 27.2 call it **Device Control and Data Access**. Since macOS 27.3, open **System & App Protection Override** in Privacy & Security, click **+**, add Snowkite (or your terminal), then **Override System Protections**: not **Choose Apps**, with which it cannot click reliably.

macOS gives these two permissions to the program that runs Snowkite: the app, or the terminal you ran `npm start` in. **They count for all of it, not for the driver alone**: a terminal's for every program started there, Snowkite's for every session, which could use them through a command, with none of the cards below and even with the Mac apps off. Claude Code's own permission for commands is then what holds it back. Take them back once you no longer use the Mac apps (see below). If a step stays open after you ticked it, restart Snowkite (and quit the terminal first, if it runs from one).

### What it asks

- The first time the agent wants an app, a card asks: **For this session**, **Always** or **Refuse**. **Always** holds for every session you turn the Mac apps on for, until you take it back in **Settings > Browser and apps > Mac apps**. The Finder, web browsers (your accounts are open there) and the apps below never offer it. You answer on the computer. Allowing an app covers all it can do, in all its windows and tabs.
- These ask at each action: password managers, Keychain Access and Passwords, System Settings, terminals, code editors and coding agents (VS Code, Cursor, Xcode, JetBrains…), automation tools (Script Editor, Automator, Shortcuts, Raycast, Alfred…), and Snowkite itself (and so does a window that shows a page of Snowkite, and any web browser while one is open there). The card then says what it is about to do: the whole text, the key, or the point of the click on the picture. "Allow once" covers that and nothing else. "Always for this session" lets the agent look, click and type in that app without asking again, until the session stops; it is not offered for passwords nor for Snowkite.
- The card names the app macOS really opens. When several apps on your Mac bear the same identifier, it names them all: a yes counts for each of them.
- In plan mode, the agent can only look.

### What it never does

- Act in a security window of macOS (a password or permission request) or in Spotlight.
- Type, press a key or take a picture while the window holds a password field.
- Press a shortcut that leaves the app, such as Cmd+Tab, Cmd+Space, Cmd+H, Cmd+Q or a screenshot.
- Act outside the window of the app it opened, in the menu bar or on the Dock.
- Look at the whole screen: a picture shows the window of that app.

A text you copied can be pasted by the agent in an app you allowed, and it then sees it: do not leave a password in the clipboard.

What the agent sees is part of its conversation with Claude, like any file it reads. Do not show it what you would not send there.

### How to stop

- **Stop**, in the tab or in the bar at the top of the window, ends it at once: it cuts the driver, turns the Mac apps off for that session and interrupts its turn. A linked phone can press it too, but cannot turn the Mac apps on or answer a card.
- **Go to the app it uses** (from the Dock): its window comes back to your screen. While you act there it waits, and goes on by itself 2 seconds after you last did something. In the other apps, each of you works on your own.
- An app the agent starts can come in front for an instant as it opens. Some do it on purpose: Snowkite puts them back behind.
- **Turn off**, at the top of the tab, switches it off for the session. So do putting the session to rest, closing it and restarting Snowkite. The apps you allowed for the session are asked again next time.

One session at a time uses the Mac apps. The others wait for their turn.

### Take the permissions back

In **System Settings > Privacy & Security**, untick Snowkite (or your terminal) under **Screen Recording** and under **Accessibility**. To remove the driver, delete `~/.open-space/computer`.

### Not supported yet

Windows and Linux, macOS older than 15, agents other than Claude, the menu bar, the Dock and drag and drop.

## Automation runs

A session started by a trigger closes on its own: 5 seconds after it calls `finish_run`, or after one hour left alone in `wait`. A new turn cancels that close. See [Automations](automations.md).
