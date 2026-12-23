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

## Interrupt, Rest, Switch off

The session menu offers three ways to stop.

- **Interrupt** stops the current turn. The session stays open and keeps its process. The MCP tool `stop_session` and the Telegram `/stop` command do the same.
- **Rest** puts the session to sleep. Its agent stops, and the session no longer takes a slot. Its next message starts the process again on the same conversation. Turning Remote Control on also brings it back. The MCP tool `rest_session` does the same.
- **Switch off** removes the session from Atrium. Its keys are dropped. If it has its own branch, you choose to merge, keep or discard it. You can pick it up again from **Resume**: it comes back with its name, and with its whole thread for 30 days. Claude Code's own transcript is not touched.

If the session started background work (sub-agents, background tasks, scheduled wake-ups), Rest asks first: what they started stops with them.

## The limit on active sessions

**Settings > New sessions > Live sessions** says how many sessions may be alive at once: 3 to 40, `12` by default. Every live `claude` process counts, including a session in `wait` that is only waiting for your next message. The change applies at once, with no restart. Lowering it stops no session: new ones wait, or are refused, until enough have ended.

When the `OFFICE_MAX_LIVE` variable is set, it wins: the page shows its number and cannot change it.

**2 places are kept for the sessions you open.** Automaton runs and pipeline agents start only while 2 places would stay free after them, so at `12` they share 10. Your own sessions may take every place.

Count about 500 MB of memory for a live session with its helper processes, and several times that while it builds. The page warns when the number you chose would take more than half of this computer's memory.

When a new session needs a process and the limit is reached, Atrium releases the live session that has been waiting the longest. It never releases a session that is working, asking you something, or keeping its process (see below). If none can be released, the new session does not start: "Too many sessions at work (12 at most): none is waiting, to make room. Stop one."

An automaton's run or a pipeline agent, which nobody is there to start again, waits its turn instead: the Automata panel shows the run "waiting for a place (10/10)", the pipeline's room says which agent waits, and **Settings > New sessions** names everyone waiting. A sleeping run or agent that gets a message from its pipeline, or news of a pull request, waits the same way before it wakes: the message is kept and sent then. It starts as soon as a place frees up (a session that ends its turn and can be released, a session put to rest, a run that ends), oldest first. After `OFFICE_SEAT_WAIT_MINUTES` (default `120`), it fails and a notification gives the reason.

A released session keeps its place and its conversation. Its next message starts a new process.

## Idle release

A session in `wait` releases its process after `OFFICE_IDLE_MINUTES` (default `30`). It resumes with the next message. If it has a scheduled wake-up, the timer runs from that wake-up instead.

## What keeps a process alive

A session is not released, by the idle timer or to make room, while any of these is true:

- a sub-agent is still running;
- a background task is still running;
- Remote Control is on;
- a scheduled wake-up is pending: a `/loop` wake-up (between 1 minute and 1 hour) or a recurring cron job created by Claude (kept for 7 days).

These sessions count toward the limit for as long as they run. With **Remote Control by default** on, new sessions start without Remote Control when fewer than 2 slots would remain free. Their button still turns it on.

## The terminal

**Settings > General > Terminal** chooses where a session's terminal opens (Ctrl/Cmd+Alt+T, the palette, the terminal button of the session):

- **In a window** (default): a terminal window of your computer, as before.
- **In Atrium**: a drawer at the bottom of the session's window.

On Windows, the **Shell** row (cmd, PowerShell, Git Bash) applies to both.

In the drawer, each tab is a real shell in the session's folder (its worktree for an isolated session). A session has up to 8 tabs. The shells keep running when you hide the drawer or reload the page, and the recent output comes back. They end when you close their tab or forget the session. The shell gets your environment without Claude's own login variables.

Keys typed in the terminal go to the shell (Escape, Ctrl+K and so on), except Ctrl/Cmd+Alt+T.

Shell code blocks in Claude's replies have a **Run** button next to Copy. A click pastes the command into the session's integrated terminal without running it; Shift+click runs it. It always uses the integrated terminal, whatever the setting. Copy stays, for another machine. On a shell that would run pasted lines one by one (cmd), a multi-line block is pasted as one line.

## Mac apps

On a Mac with macOS 15 or later, a session on Claude can use the apps of your Mac: open one, see its window, click, type and scroll in it. It is off by default.

### Turn it on

Open the session's **Mac apps** tab and click **Turn on for this session**. The tab is offered for the sessions you opened yourself, on Claude, in a trusted folder: not for the runs of a trigger or a pipeline, nor for a session started by another agent. The agent gets the tools with your next message, on the same conversation. A session with a sub-agent, a background task or Remote Control gets them once that is over.

The first time, the tab shows what is missing:

1. **The driver.** Click **Install** to download [Peekaboo](https://github.com/openclaw/Peekaboo) (MIT licence, 36 MB) with npm, into `~/.open-space/computer`. Atrium checks the program before it starts it.
2. **Screen Recording**, so that the agent can see the windows.
3. **Accessibility**, so that it can click and type. macOS 27.0 to 27.2 call it **Device Control and Data Access**. Since macOS 27.3, open **System & App Protection Override** in Privacy & Security, click **+**, add Atrium (or your terminal), then **Override System Protections**: not **Choose Apps**, with which it cannot click reliably.

macOS gives these two permissions to the program that runs Atrium: the app, or the terminal you ran `npm start` in. **They count for all of it, not for the driver alone**: a terminal's for every program started there, Atrium's for every session, which could use them through a command, with none of the cards below and even with the Mac apps off. Claude Code's own permission for commands is then what holds it back. Take them back once you no longer use the Mac apps (see below). If a step stays open after you ticked it, restart Atrium (and quit the terminal first, if it runs from one).

### What it asks

- The first time the agent wants an app, a card asks: **For this session**, **Always** or **Refuse**. **Always** holds for every session you turn the Mac apps on for, until you take it back in **Settings > New sessions > Mac apps**. The Finder, web browsers (your accounts are open there) and the apps below never offer it. You answer on the computer. Allowing an app covers all it can do, in all its windows and tabs.
- These ask at each action: password managers, Keychain Access and Passwords, System Settings, terminals, code editors and coding agents (VS Code, Cursor, Xcode, JetBrains…), automation tools (Script Editor, Automator, Shortcuts, Raycast, Alfred…), an app macOS cannot identify, and Atrium itself (and so does seeing or acting in any app while a page of Atrium on this computer has the focus, or in a web browser while one is on screen). The card then says what it is about to do: the whole text, the key, or the point of the click on the picture. A yes covers that and nothing else.
- The card names the app macOS really opens. When several apps on your Mac bear the same identifier, it names them all: a yes counts for each of them.
- In plan mode, the agent can only look.

### What it never does

- Act in a security window of macOS (a password or permission request), or while Spotlight is on screen.
- Type, press a key or take a picture while a password field has the focus.
- Type or press a key while a panel of another app (a launcher such as Raycast or Alfred, a terminal's drop-down, a recorder's bar) is over the screen: such a panel can take the keys. The agent names it, close it and it can go on. Menu bar icons, notifications and input methods do not count.
- Press a shortcut that leaves the app, such as Cmd+Tab, Cmd+Space, Cmd+H, Cmd+Q or a screenshot.
- Click in a window of an app that is not in front, in the menu bar or on the Dock.
- Look at the whole screen: a picture shows the window of the app in front.

A text you copied can be pasted by the agent in an app you allowed, and it then sees it: do not leave a password in the clipboard.

What the agent sees is part of its conversation with Claude, like any file it reads. Do not show it what you would not send there.

### How to stop

- **Stop**, in the tab or in the bar at the top of the window, ends it at once: it cuts the driver, turns the Mac apps off for that session and interrupts its turn. A linked phone can press it too, but cannot turn the Mac apps on, answer a card or resume.
- **Move the mouse** between two of the agent's actions and it pauses, until you click **Let it go on**. A message to the agent does not lift the pause. For 3 seconds after you answer a card or click that button, moving the mouse pauses nothing.
- If you go to Atrium while the agent works, it brings its app back in front, unless a password field has the focus or macOS shows a security window or Spotlight. An app it asks for each time, such as a terminal, comes back only after your yes. Only moving the mouse pauses it.
- **Turn off**, at the top of the tab, switches it off for the session. So do putting the session to rest, closing it and restarting Atrium. The apps you allowed for the session are asked again next time.

One session at a time has the mouse. The others wait for their turn.

### Take the permissions back

In **System Settings > Privacy & Security**, untick Atrium (or your terminal) under **Screen Recording** and under **Accessibility**. To remove the driver, delete `~/.open-space/computer`.

### Not supported yet

Windows and Linux, macOS older than 15, agents other than Claude, the menu bar, the Dock and drag and drop.

## Automation runs

A session started by a trigger closes on its own: 5 seconds after it calls `finish_run`, or after one hour left alone in `wait`. A new turn cancels that close. See [Automations](automations.md).
