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

## Automation runs

A session started by a trigger closes on its own: 5 seconds after it calls `finish_run`, or after one hour left alone in `wait`. A new turn cancels that close. See [Automations](automations.md).
