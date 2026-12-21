# The `open-space` MCP server

[Français](mcp.fr.md) · [Guide index](README.md)

Open Space serves an MCP server named `open-space` (Streamable HTTP). Through it an agent can manage triggers, start sessions, add someone to the crew, make mods and dashboards, and change a few display settings. It never reaches keys, secrets, the allowed folders, security settings or folder trust.

## Who uses it

| Caller | Address | How it gets it |
|---|---|---|
| Each session | `/mcp/<session>/<key>` | Given automatically to every session. A session in a folder you have not approved does not get it. Its calls go through Claude Code's permissions like any tool. It lists a short set of tools, see [What a session lists](#what-a-session-lists). |
| An external program | `/mcp/external/<key>` | Turned on by you, see below. |
| A Telegram bot's agent | `/mcp/messenger/<bot>/<key>` | Given automatically to the bot's agent. See [Telegram bots](telegram.md). |

The server only listens on `127.0.0.1`. A program on another computer cannot reach it.

## External access

1. Open **Automata > External access**.
2. Choose **Turn on external access**. The panel shows the MCP address (keep it secret: it holds the key), a JSON configuration, and the command for Claude Code:

   ```
   claude mcp add --transport http open-space <address>
   ```

3. **Regenerate the key** replaces it: the old address stops working at once. **Turn off** deletes it.

The key is kept in `mcp-key` under `OFFICE_DIR`.

## What a session lists

A session does not list the whole catalogue below as tools: that would cost about 17,900 tokens of every conversation before the first message. It lists these instead:

- The tools it uses without asking: `set_pending`, `tag_session`, `move_to_section`, `list_section`, `link_pull_request`, `watch_pull_request`, `unwatch_pull_request`, plus `rename_session` and `finish_run`.
- `switch_browser` and `keep_signed_in`, which Claude Code always asks you about.
- The tools its trigger's or pipeline's rules (`allowedTools`) allow by name. A rule for the whole `open-space` server lists every tool, as before.
- Three tools that reach all the others:

| Tool | What it does |
|---|---|
| `find_operations` | Searches the operations by words of their name or description, or gives the ones named in `names`: description and input schema. It lists the 10 best matches at most for a search. No permission prompt. |
| `read_operation` | Runs a read-only operation by `name`, with its `arguments` (`list_triggers`, `list_mods`...). It refuses one that changes something. |
| `run_operation` | Runs any other operation by `name`, with its `arguments`. It does the same as calling the operation's own tool. |

So a session that wants `create_trigger` calls `find_operations` with `{"query": "create trigger"}`, reads the schema it gets back, then calls `run_operation` with `{"name": "create_trigger", "arguments": {...}}`. The server tells the session this in its instructions.

Permissions stay where they were. `read_operation` and `run_operation` ask like any tool, and the prompt shows the operation and its arguments, not the wrapper. `switch_browser` and `keep_signed_in` are never run through them: they are refused there and called directly, so Claude Code still asks you each time. Neither tool can run another one of the three.

The external program and a Telegram bot's agent keep the full list of tools, as the table below gives it. A call to any operation by its own name still works for a session: `tools/call` accepts the old names, listed or not.

Run `node scripts/mcp-tools-size.ts` in the repository to print these sizes. A token is about 3.5 characters of JSON.

| Caller | Tools before | Tokens before | Tools now | Tokens now |
|---|---|---|---|---|
| Session | 58 | 17,855 | 14 | 3,099 |
| Pipeline agent | 58 | 17,855 | 21 | 4,177 |
| Session with workers (Codex) | 61 | 18,405 | 14 | 3,110 |
| External program | 46 | 15,566 | 46 | 15,566 |
| Telegram bot's agent | 15 | 2,696 | 15 | 2,696 |

## Tools

"All" means sessions, the external program and a bot's agent. A session reaches the tools it does not list through `run_operation`.

| Tool | Callers | What it does |
|---|---|---|
| `list_triggers` | All | Lists the triggers and their latest runs, without their tokens. |
| `create_trigger` | All | Creates a cron or webhook trigger. `name`, `prompt` and `kind` are required. The folder defaults to the caller's. |
| `update_trigger` | All | Changes a trigger. Only the fields given change. |
| `run_trigger` | All | Starts a trigger now. A webhook trigger that already runs 3 times queues it. A cron trigger whose previous run still works skips it (a run that only waits for the answer to its question does not count); only **Run now** and `/run` on Telegram start beside it. From a trigger's run, only a trigger listed in its trigger's `mayStart` (never in plan mode). |
| `create_session` | All | Starts a session with a first message. `prompt` is required. Optional: `cwd`, `name`, `model`, `permissionMode`, `role`, `remote` (default `false`), `section` (an existing section of the list), `tags`, `effort`, `isolate` (a branch of its own) and `resumeId` (go on with a conversation). Started by an automaton's run or a pipeline agent, the session follows the "Sessions it starts" setting of its trigger or pipeline: by default it goes to rest as soon as a turn of its ends with nothing left for you (`restsWhenDone` in the answer); hidden (`hidden`), it shows neither in the list nor in the room while it asks nothing. |
| `list_roles` | All | Lists the Claude Code roles (`.claude/agents`) a folder can use. |
| `create_agent` | All | Adds someone to the crew, with optional jobs among `cyber`, `devops`, `tech`, `product`, `design`, `data`, `marketing`, `hr`. |
| `list_mods` | All | Lists the mods with their id, name and folder. |
| `create_mod` | All | Makes a new mod from a request. From a session, by default the session gets the folder and writes the mod itself. `build: "session"` hands it to a new session instead, which is also what happens from outside. |
| `update_mod` | All | Asks for a change to a mod. Its session, or a new one in its folder, makes it. |
| `delete_mod` | All | Deletes a mod. Its folder goes to the Trash. |
| `list_dashboards` | All | Lists the dashboards: grids of mods. |
| `save_dashboard` | All | Makes a dashboard, or replaces the tiles of one. The grid has 12 columns. |
| `delete_dashboard` | All | Deletes a dashboard. Its mods stay. |
| `get_settings` | All | Reads the settings listed below. |
| `update_settings` | All | Changes some of those settings. Any other key refuses the whole request. |
| `list_sessions` | All | Lists the sessions: state, what they wait for, what they said last. A session does not see the hidden ones that ask nothing. |
| `send_message` | External, bot | Sends a message to a session, as if typed in Open Space. It waits for the end of a turn under way. |
| `stop_session` | External, bot | Interrupts what a session is doing, like Interrupt in Open Space. The session stays open and keeps its place. |
| `rest_session` | All | Puts a session to rest, like Rest in Open Space: its process and browser stop, which frees its place. A turn under way is cut short, without asking. Its next message wakes it up. A session may only rest the ones it started itself with `create_session`; any other is refused. |
| `set_remote` | External, bot | Turns Remote Control on or off for a session. |
| `tag_session` | Session, external | Puts a tag on the calling session, or takes it off with `remove: true`. `sessionId` tags another one: from a session, only one it started with `create_session`; from outside, any. `dismissSuggested: true` drops the suggested tag. |
| `list_tag_rules` | Session, external | Lists the rules of Settings > Tags and sections (the PR status group and the others, in order), the repositories already seen with their sessions and working copies, your tags and sections. |
| `save_tag_rule` | Session, external | Makes a rule or replaces one (`id`, a PR status row too): `when` (all must hold: `repo`, `text`, `pr`, `run`) and `actions` (`add`, `remove` a tag, `section`), `on`, `position`. A new tag joins your tags. |
| `delete_tag_rule` | Session, external | Deletes a rule or a PR status row. The tags and sections it gave stay. |
| `move_tag_rule` | Session, external | Moves a rule (or a row within its group) to `position`: the highest rule wins the section. |
| `set_status_rules` | Session, external | Makes the PR status group (open to main or master: To MEP, to staging: To staging, merged: Done, no PR: In progress), or changes it: `on`, `repos`, `sections` (also file into a section of the same name), `reset`, `delete`. |
| `rename_tag` | Session, external | Renames a tag everywhere: sessions, pipeline runs, your saved tags and the sections filed by tag. |
| `tune_session` | Session, external | Changes a session's `model`, `effort` or `permissionMode`. From a session, only one it started with `create_session`, and the permission mode only goes down. |
| `duplicate_session` | Session, external | Copies a session's conversation into a new session. From a session, only one it started with `create_session`. |
| `pin_session` | All | Pins a session (`sessionId`, else the caller's own) or a pipeline run (`runId`) at the top of the list, or unpins it (`pinned`). |
| `manage_section` | All | Renames (`rename`), moves (`move`: `up` or `down`) or deletes (`delete: true`) a section of the list, found by name. Its sessions go back to "To sort". |
| `pipeline_run` | All but a pipeline's own agents | Acts on a pipeline run: `action` is `stop`, `halt`, `continue` or `reopen`; `name` renames it. |
| `configure_mod` | All | Changes a mod's `name`, `icon`, `refresh` (seconds) or `refreshTrigger`. Its variables are never touched from here. |
| `answer_permission` | External | Answers what a session waits for: a permission with `allow`, `deny` or `always` (when offered), or a question with its answers. A request for keys can only be answered in Open Space. |
| `send_file` | Session, bot | Sends a file to your Telegram chat by its absolute path, with an optional caption. The bot is optional when you have only one. |
| `rename_session` | All | Renames a session (`sessionId`, else the caller's own) or a pipeline run (`runId`). |
| `set_pending` | Session | Sets what the calling session leaves pending, one short line per item (8 at most), replacing the previous list: a PR to open, a key to provide. An empty list clears it. The lines show in the Status panel, under « Left pending ». |
| `finish_run` | Session | For a trigger's run only: says the task is done. The session closes at the end of the turn, and its conversation stays in Resume. Optional `quiet: true`: nothing for the user, the bots are not told this run finished (its files and an error still are). Anywhere else it returns an error. |
| `switch_browser` | Session | Switches the session to "My Chrome" (your real Chrome, the default) or to the shared browser, only when you asked for it. Claude Code always asks for your yes, whatever the mode: in Open Space, on Telegram, or in the Claude app with Remote Control. Once approved, the session is relaunched with that browser at the end of its turn and goes on by itself. |

No tool switches a session off: do that from the interface. See [Sessions](sessions.md).

A session or a bot cannot set a trigger's rules (`allowedTools`) nor the triggers its runs may start (`mayStart`). Only the external program can.

## Settings reachable over MCP

`language`, `theme`, `pet`, `festivals`, `officeLife`, `notifications`, `autoTag`, `autoTagRule`, `remoteByDefault`, `model`, `effort`, `idleCompact`, `timeFormat`, `timestamps`, `turnDuration`, `detailedActions`, `reduceMotion`, `windowStyle`, `tagColors`, `copyOnSelect`, `autoPip`, `railMods` (6 mods at most), `automataPaused` (never from an automaton's run) and `tagRules` (the rules, as a whole: the tools above are simpler).
