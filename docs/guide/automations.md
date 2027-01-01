# Automations and triggers

[Français](automations.fr.md) · [Guide index](README.md)

A trigger starts a session on its own, at a set time (cron) or when another program calls its webhook. It can first run a [script](#scripts) that decides whether there is something to do, or run only a script. You manage triggers in the **Automata** panel, **Triggers** tab. It opens from the automaton in the room, or from **Settings > Automatons and connections**.

## Creating a trigger

| Field | What it does | Default |
|---|---|---|
| Name | As it shows in the list. Its runs take this name, with a number when it is taken. 60 characters at most. | |
| Project folder | Where the session runs. It must be inside one of the allowed folders. | |
| First message | Sent to the session each time it starts. 20,000 characters at most. | |
| Starts | A session, a pipeline, or [a script only](#scripts). | a session |
| Condition | A [script](#scripts) run before anything starts. | off |
| Starts | At a set time (cron) or from a webhook. | cron |
| Schedule | A 5-field cron, local time: minute hour day month weekday. | `0 8 * * 1-5` (8 am on weekdays) |
| Claude Code role | A `.claude/agents/<role>.md` file of the project or of `~/.claude`, run with `--agent`. | none |
| Model | The session's model. | empty |
| Permission mode | What the session may do without asking you. | `auto` |
| Rules | Tools it may use without asking, on top of its mode. One rule per line in Claude Code's format, 40 at most. | none |
| May start | The other triggers its runs may start themselves with `run_trigger` (a coordinator and its workers). Set in Snowkite only, never from a session. | none |
| Keys | Values handed to every run through `os-secret`, pasted here or chosen among your saved keys (see below). | none |
| Remote Control | Follow the run and approve from the Claude app on your phone. | on |
| Browser for your accounts | As in the settings, the shared browser, or "My Chrome" (your real Chrome through Claude in Chrome). Snowkite opens Chrome in the background when it is closed (macOS). Set in Snowkite only, never from a session. | as in the settings |
| Tell | The Telegram bots that get what its runs wait for and the files they send. | none |
| Tell when done | Also sends the last answer of each run to those bots. Off, a run you replied to or answered from Telegram still sends its next answer, unless Remote Control is on for it. | on |
| Cost cap ($) | The run stops once it has spent this much, estimated at list prices, with the sessions and pipelines it started: all of them stop. 1,000 at most. | no cap |
| Time cap (min) | The run stops after this many minutes, with what it started. The time a pipeline only waits for **Your go** does not count. 1,440 at most. | no cap |
| On | Off, the trigger no longer starts on its own. | on |

You can have 50 triggers at most.

Right-click a trigger, then **File in…**, to put it in a section of your own (Work, Home…), or drag it there. A right-click where the list is empty makes an empty section. The Pipelines page has the same sections, and each page only shows those it uses. Double-click a section's name to rename it, right-click it to move or delete it.

The rule shortcuts add these rules:

| Shortcut | Rules |
|---|---|
| Read the code | `Read`, `Grep`, `Glob` |
| Edit files | `Edit`, `Write` |
| Run npm scripts | `Bash(npm test *)`, `Bash(npm run *)` |
| Commit | `Bash(git add *)`, `Bash(git commit *)` |
| Push | `Bash(git push *)` |
| Open a PR | `Bash(gh pr create *)` |

Anything not covered by the mode or the rules waits for your go, in Snowkite, on Telegram, or in the Claude app with Remote Control.

The folder must have been approved once if its settings run code (hooks, MCP servers). Nobody is there to answer that question when a trigger fires, so the run fails until you open a session in that folder from Snowkite and approve it.

## Where each run works

**Session of each run**, on the trigger, says where its runs work:

- **New** (the default): a session of its own, in the folder.
- **Worktree**: a session on a branch of its own. When the run says it is done, the worktree is removed if it holds nothing; else its branch waits for you like any other. The folder must be in a git repository.
- **Same**: the session of the last run goes on, with its conversation, one run at a time. Its caps start afresh at each run. If you switched it off, or changed the trigger's folder, agent, role or rights, the next run opens a new one.

## Cron triggers

Snowkite checks the schedules every 20 seconds and starts each matching trigger once per minute. One run at a time: while the previous run works or waits for your go, the next start is skipped. A run you start yourself (**Run now**, `/run` on Telegram) always starts, beside the one still at work; the schedule then waits until both are done. A run that only waits for your answer to its question does not hold the trigger: the next one starts, and your answer still reaches the run that asked (one such run at a time).

## Webhook triggers

Each webhook trigger has its own address, shown in the trigger once it is created:

```
http://127.0.0.1:<port>/hooks/<trigger id>/<token>
```

A `POST` to that address starts a run. The request body (64 KB at most, otherwise `413`) is added to the first message as data inside a fenced block, never as instructions. A [script](#scripts) reads it on its standard input. JSON is pretty-printed. The server answers `202` with `{"outcome": "..."}`, or `404` when the trigger does not exist, is paused, or the token is wrong. A call that has to wait for a free place is answered right away (`"outcome": "seat"`) and starts later.

A sender that tries again does not start a second run: a delivery with the same identifier within 24 hours gets the outcome of the first one. A run that failed or was skipped starts again. The identifier is read from `X-GitHub-Delivery`, `X-Gitea-Delivery`, `X-Forgejo-Delivery`, `X-Atlassian-Webhook-Identifier`, `Linear-Delivery`, `X-Shopify-Webhook-Id`, `Webhook-Id`, or from `Idempotency-Key`, which you can add to your own calls. Without one, every call is a run.

```
curl -X POST --data '{"issue": "PROJ-123"}' http://127.0.0.1:4848/hooks/<trigger id>/<token>
```

Each call starts its own session, up to 3 at once by default. **Runs at once**, on the trigger, sets it from 1 to 20. The next calls wait in a queue, in order, 20 at most. Calls beyond that are skipped. A queue lives in memory: calls still waiting when Snowkite stops are lost and marked as such. Lowering the number stops no run.

A run also needs a free [place](sessions.md#the-limit-on-active-sessions) among the live sessions, and 2 places are always kept for the sessions you open. When the others are all taken, the run shows "waiting for a place", starts by itself when one frees, and the call gets its answer only then.

### From an online service

The address above only answers this computer. For Jira, GitHub or another online service:

1. Run a tunnel to the webhooks port. That port is `PORT + 1` (`4849` by default, `OFFICE_HOOKS_PORT` to change it) and only answers webhooks. For a quick try: `cloudflared tunnel --url http://localhost:4849`.
2. Paste the public address the tunnel gives you in **Settings > Automatons and connections > Webhooks public address**. It must start with `https://`.
3. Copy the trigger's address again: it now starts with the public address.

## Running and testing

- **Run now** starts a real run right away, with the first message.
- **Simulate a call** (webhook triggers) sends a body as if the webhook had received it, in plan mode and without any rule: the session says what it would do and changes nothing.

The trigger keeps its last 100 runs. Each has a source (`cron`, `webhook`, `manual`, `agent`, `test`) and an outcome: script running, started, queued, cancelled, skipped or failed. A queued call can be cancelled.

## Keys

The keys of a trigger are given to each run's `os-secret` when it starts. The session gets their names, not their values. Once saved they cannot be read again, only replaced. They are kept in the vault with the scope "this trigger" (without a vault, in `trigger-keys.json`). They never go through the MCP server.

**Choose a saved key** gives the trigger one or more keys of **Settings > Keys**: those kept for everywhere, and those of its project (its folder's, or its condition's folder's when it launches a pipeline). The trigger keeps a link, not a copy: replace the key in the settings, and the next run of every linked trigger gets the new one. One name stands for one key: choosing one replaces the key pasted here under the same name, and the other way round.

A linked key that is deleted, unreadable or another project's shows in amber on the trigger. A run that needs it does not start, and says which one is missing. Saving it again, under the same name and scope, is enough to repair the link.

Only you make this link, in Snowkite: never a session, a bot or an external program. Without a link, the runs get no key of a project or of everywhere. It takes the vault, so the desktop app. See [Secrets](secrets.md).

## Ending a run

A run's session can call the MCP tool `finish_run` once its task is done and nothing waits for you. It closes 5 seconds after the end of that turn, and its conversation stays in Resume. With `quiet: true`, the run says it has nothing for you: the Telegram bots are not told it finished, even with **Tell when done** on (the files it sent and an error still are). That choice is per run: the trigger's **Tell when done** stays as it is for the others. A run that never calls it closes after one hour left alone in `wait`. A new turn cancels the close.

## Scripts

A script is a command Snowkite runs itself, with no agent and no model: it costs no tokens. It can be the **condition** of a trigger, the whole run of a **script-only** trigger, or a **step of a pipeline**.

It also has no permission prompt and no sandbox: it does what your user account can do. So only you write or change a script, at this computer (or from a linked device you gave full access). Sessions, bots and external programs never do (see [MCP server](mcp.md)), and a device without full access sees neither the command nor the key names.

**Warning.** A command that runs a file of the project (`npm test`, `make`, `./deploy.sh`) runs what an agent wrote there, with your rights and the keys you gave the script. Keep a script that holds a key or pushes outside the project. Even `git` reads the repository's hooks and settings, which an agent working there can change.

### On a trigger

- **Condition**: a switch in the trigger's form. The script runs first, and the session or pipeline starts only when it exits with `0`. With **Give its output to the run**, what it wrote to standard output (the last 4,000 characters) is added to the first message, or to the pipeline's task, as data, never as instructions.
- **A script only**, in **Starts**: the trigger runs the script and no agent, so it needs no first message. Its exit code, duration and the end of its output are kept in the trigger's runs. A failure is notified, a success is not.

A run waits for its script like it waits for its session: a cron trigger skips the next start meanwhile, and a webhook trigger counts it among its runs at once. A condition that fails shows in the runs with the reason, and its first failure is notified: the next ones in a row are not, until it works again. **Simulate a call** runs no condition, and is not offered for a script only. A one-off trigger with a condition stays on until the condition says go.

### Exit codes

| Exit code | Condition, or script only | Step of a pipeline |
|---|---|---|
| `0` | Go. Alone: succeeded. | OK |
| `118` | Nothing to do: the run is skipped, not failed. | KO |
| Anything else, or past the time limit | Error: nothing starts. | KO |

Why `118`: `1` is what most broken programs return, and `77` and its neighbours are curl's own errors. A check that crashed must never look like an empty inbox.

Runs that found nothing to do, one after the other, make a single line in the runs, with their count.

A condition has to be right about failure too: capture the answer first and exit with the error's code when the call fails, then exit `118` when the answer is empty.

```sh
issues=$(gh issue list --label ready --json number,title --jq '.[] | "#\(.number) \(.title)"') || exit $?
[ -n "$issues" ] || exit 118
printf '%s\n' "$issues"
```

In a pipe (`gh ... | grep ...`), a failed `gh` would look like nothing to do.

### Standard input

| Where | What the script reads |
|---|---|
| Trigger called by its webhook | The request body, as received. |
| Trigger started with `/run <name> <text>` on Telegram | The text. |
| Trigger started any other way (cron, **Run now**, `run_trigger`) | Nothing. |
| Step of a pipeline | One JSON line: the task, and what the steps it waits for gave. |

The line of a step looks like this, where `output` is the end of what a script wrote, or an agent's last answer (4,000 characters at most each):

```json
{"task":"Fix issue #12","before":[{"name":"Tests","output":"12 passed"}]}
```

```sh
jq -r '.task, (.before[] | "\(.name): \(.output)")'
```

Webhook data and the words of agents only arrive there, never inside the command.

### Environment, keys, folder, time

- **Shell**: the command runs like a `!` command, with your shell (`$SHELL`, `cmd.exe` on Windows). The examples here are for sh, bash and zsh.
- **Environment**: what a session gets (`PATH`, `HOME`, the names in `OFFICE_ENV_PASSTHROUGH`, see [Settings](settings.md)), without Claude's token nor any `ANTHROPIC_*`, plus the keys the script names.
- **Keys**: names only, one per line, given as environment variables. A trigger's script gets them from the trigger's own **Keys**, which every session of the trigger can use too. A step's script gets the keys given to the pipeline run, then those saved for the project or everywhere (see [Secrets](secrets.md)). A key that is missing stops the run before the command starts. Values of those keys are masked in the output.
- **Folder**: a condition runs in its **Script folder**, else in the trigger's folder (a trigger that launches a pipeline has none: give the condition its own). A script only runs in the trigger's **Project folder**. A step's script runs in the step's folder, else in the pipeline's. It must be inside one of the allowed folders.
- **Time**: 10 minutes by default, from 1 to 1440. Past it, the script and what it started are stopped.

### A step of a pipeline

A script step has no session: the pipeline view shows its state, and opening it shows its exit code, duration and the end of its output (both streams, 4,000 characters). The agents that wait for it get that too, as data. It waits like an agent does: after other steps, for your go, for a delay, for a pull request an agent opened, or for the lead. An agent or the lead never sends it back, and the lead starts it only when it waits for the lead.

On a KO, **If its verdict is KO** applies as for an agent: the pipeline stops (the default), the lead decides, or it goes on. Or link its KO to an agent: that agent gets the output and goes back to work, and the script runs again once it is done (10 times at most). To link it, drag the step's red dot onto the agent, or pick **Send back** in the step's panel (a click on the dot takes you there). The same goes for an agent's step.

A script that had passed runs again when the work before it is redone, whoever sent it back: a review, another script, the lead or you. The agent that sent the work back looks at it again only once the scripts between them have passed, and it gets their output. This goes for every script after that work, a push included: put **Your go** on one that must not run again by itself.

**Stop** also stops a running script and what it started, and so does closing the run. **Continue** runs that script again **from its start**, so write one that can run twice. A script that waits for your go asks for it again before each run. Quitting Snowkite stops the scripts too: a step can then be relaunched, and a trigger's run is marked failed. On a trigger, the **Stop** button of a run stops its script.

### A full example

The pipeline "Ready issues", in the project's folder, is started by a cron trigger `0 8 * * 1-5` with **Condition**, **Give its output to the run**, and the project as **Script folder**:

| # | Step | What it is | When it starts |
|---|---|---|---|
| 0 | Anything new? | The trigger's condition: the three lines above. | At 8 on weekdays. |
| 1 | Code | An agent: "Take the label `ready` off the first issue of the list, fix it on a new branch, commit." | At launch. |
| 2 | Tests | A script: `npm test` | After Code. Its KO output is linked to Code. |
| 3 | Review | An agent, **Done when**: its verdict. | After Tests. Its KO output is linked to Code. |
| 4 | Publish | A script: `git push -u origin HEAD && gh pr create --fill` | After Review, with **Your go**. |

Nothing to do costs nothing: no session starts. Failed tests go back to Code with their output, then run again. What Code changes after a KO of Review goes through Tests again, then Review looks at it. Only Publish pushes, after your go, so the agents need no right to push.

A trigger on a schedule skips a start as long as the pipeline it launched is still at work: an agent, a script, or a step waiting for your go. A pipeline left open on a failed agent or a KO does not hold it back. Taking the label off keeps the next check from picking the same issue.

`npm test` runs files the agents wrote: give it no key. Publish is written in Snowkite, outside the project, but `git push` still runs the repository's hooks: read the diff before your go.

## From an agent

Sessions, an external program and a Telegram bot can manage triggers through the MCP server: `list_triggers`, `create_trigger`, `update_trigger`, `run_trigger`. Only the external program can set a trigger's rules. A trigger's run, or a session it started, never creates or changes a trigger, deletes none but the run's own, and only starts those its trigger lists in **May start**; a test starts none. See [MCP server](mcp.md).
