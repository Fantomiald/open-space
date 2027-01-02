# The `open-space` MCP server

[Français](mcp.fr.md) · [Guide index](README.md)

Snowkite serves an MCP server named `open-space` (Streamable HTTP). Through it an agent can manage triggers, start sessions, add someone to the crew, make mods and dashboards, and change a few display settings. It never reaches keys, secrets, the allowed folders, security settings or folder trust, and never writes a [script](#scripts).

## Who uses it

| Caller | Address | How it gets it |
|---|---|---|
| Each session | `/mcp/<session>/<key>` | Given automatically to every session. A session in a folder you have not approved does not get it. Its calls go through Claude Code's permissions like any tool. |
| An external program | `/mcp/external/<key>` | Turned on by you, see below. |
| A Telegram bot's agent | `/mcp/messenger/<bot>/<key>` | Given automatically to the bot's agent. See [Telegram bots](telegram.md). |

The server only listens on `127.0.0.1`. A program on another computer cannot reach it.

## External access

1. Open **Automations > External access**.
2. Choose **Turn on external access**. The panel shows the MCP address (keep it secret: it holds the key), a JSON configuration, and the command for Claude Code:

   ```
   claude mcp add --transport http open-space <address>
   ```

3. **Regenerate the key** replaces it: the old address stops working at once. **Turn off** deletes it.

The key is kept in `mcp-key` under `OFFICE_DIR`.

## Tools

"All" means sessions, the external program and a bot's agent.

| Tool | Callers | What it does |
|---|---|---|
| `list_triggers` | All | Lists the triggers, without their tokens: a short row each, or whole ones with their prompt, settings and latest runs. Optional: `ids`, `name`, `cwd`, `enabled`. See [Short answers](#short-answers). |
| `create_trigger` | All | Creates a cron or webhook trigger. `name`, `prompt` and `kind` are required. `atOnce` (webhook triggers only) is how many of its runs work at once, 1 to 20, default 3. `runIn` is where each run works: `new` (default), `worktree` (a branch of its own) or `same` (the last run's session). The folder defaults to the caller's. Answers the id, the name and what differs from the default. |
| `update_trigger` | All | Changes a trigger. Only the fields given change, `atOnce` included (1 to 20). Answers the id, the name and what changed. |
| `run_trigger` | All | Starts a trigger now. A webhook trigger with `atOnce` runs at work queues it. A cron trigger whose previous run still works skips it (a run that only waits for the answer to its question does not count); only **Run now** and `/run` on Telegram start beside it. From a trigger's run, only a trigger listed in its trigger's `mayStart` (never in plan mode). |
| `list_pipelines` | All | Lists the pipelines: a short row each, or whole ones with their lead, agents and last run. Optional: `ids`, `name`, `cwd`. See [Short answers](#short-answers). |
| `create_pipeline` | Session, external | Creates a pipeline. `name`, `lead` and `members` are required. Answers the id, the name, the folder, the permission mode and the agents' names. Refused from a pipeline's own agents and a trigger's runs. |
| `update_pipeline` | Session, external | Changes a pipeline. Only the fields given change; `members` given replace them all. Answers the id, the name and what changed. Refused like `create_pipeline`. |
| `create_session` | All | Starts a session with a first message. `prompt` is required. Optional: `cwd`, `name`, `model`, `permissionMode`, `role`, `remote` (default `false`), `section` (an existing section of the list), `tags`, `effort`, `isolate` (a branch of its own), `resumeId` (go on with a conversation), `account` and `provider`. `provider` picks the agent: `claude` (default), `codex`, `gemini`, `kimi`, `opencode` or one you added, by id or name. An agent or account that is not ready is refused and nothing starts; a model the agent does not offer falls back on its default, and `notes` in the answer says so. The new session never has more rights than the one that starts it, so its mode may be lower than asked. `provider` is refused from a chat, an automation's run, a pipeline agent and the sessions those start. Started by an automation's run or a pipeline agent, the session follows the "Sessions it starts" setting of its trigger or pipeline: by default it goes to rest as soon as a turn of its ends with nothing left for you (`restsWhenDone` in the answer); hidden (`hidden`), it shows neither in the list nor in the room while it asks nothing. |
| `list_accounts` | All | Lists the Claude accounts (signed in, default, usage), then the other agents `create_session` can start a session on (`kind: "agent"`): ready or why not, and their models once a session ran on them. |
| `list_roles` | All | Lists the Claude Code roles (`.claude/agents`) a folder can use. |
| `create_agent` | All | Adds someone to the crew, with optional jobs among `cyber`, `devops`, `tech`, `product`, `design`, `data`, `marketing`, `hr`. |
| `list_mods` | All | Lists the mods with their id, name and folder. |
| `read_mod` | Session, external | Reads through a mod, with the account you connected it to: Jira or Linear tickets, Sentry errors, and what any mod's page saved. Without `action`, lists what the mod can do. |
| `act_on_mod` | Session, external | Acts through a mod in your name: fill any field of a ticket by its name, move it, comment on it, resolve an error. A refused move answers with the fields to fill. The mod's window refreshes at once. Refused in plan mode. |
| `create_mod` | All | Makes a new mod from a request. From a session, by default the session gets the folder and writes the mod itself. `build: "session"` hands it to a new session instead, which is also what happens from outside. |
| `update_mod` | All | Asks for a change to a mod. Its session, or a new one in its folder, makes it. |
| `delete_mod` | All | Deletes a mod. Its folder goes to the Trash. |
| `list_dashboards` | All | Lists the dashboards: grids of mods. |
| `save_dashboard` | All | Makes a dashboard, or replaces the tiles of one. The grid has 12 columns. |
| `delete_dashboard` | All | Deletes a dashboard. Its mods stay. |
| `get_settings` | All | Reads the settings listed below, and the [places](#places) of the live sessions. |
| `update_settings` | All | Changes some of those settings. Any other key refuses the whole request. |
| `save_style` | All | Makes a theme of your own, or changes one: six colours, the rest follows. Put on at once, unless `show: false`. |
| `delete_style` | All | Deletes one of your themes, or gives a built-in one its colours back. |
| `add_wallpaper` | All | Copies a picture of this computer among your wallpapers and shows it. |
| `delete_wallpaper` | All | Deletes one of your wallpapers. |
| `list_sessions` | All | Lists the sessions: state and what kind of answer they wait for, and in whole ones what exactly they wait for and what they said last. A session does not see the hidden ones that ask nothing. Optional: `ids`, `name`, `cwd`, `state`. See [Short answers](#short-answers). |
| `send_message` | All | Sends a message to a session. It waits for the end of a turn under way. From outside or a bot, as if typed in Snowkite. From a session, it says who writes and that it is not you; refused to a session in a freer permission mode, unless it started it. A run or a pipeline's agent only writes to the sessions it started. |
| `stop_session` | External, bot | Interrupts what a session is doing, like Interrupt in Snowkite. The session stays open and keeps its place. |
| `rest_session` | All | Puts a session to rest, like Rest in Snowkite: its process and browser stop, which frees its place. A turn under way is cut short, without asking. Its next message wakes it up. A session may only rest the ones it started itself with `create_session`; any other is refused. |
| `set_remote` | External, bot | Turns Remote Control on or off for a session. |
| `tag_session` | Session, external | Puts a tag on the calling session, or takes it off with `remove: true`. `sessionId` tags another one: from a session, only one it started with `create_session`; from outside, any. `dismissSuggested: true` drops the suggested tag. |
| `list_tag_rules` | Session, external | Lists the rules of Settings > Tags and sections (the PR status group and the others, in order), the repositories already seen with their sessions and working copies, your tags and sections. |
| `save_tag_rule` | Session, external | Makes a rule or replaces one (`id`, a PR status row too): `when` (all must hold: `repo`, `text`, `pr`, `run`) and `actions` (`add`, `remove` a tag, `section`), `on`, `position`. A new tag joins your tags. |
| `delete_tag_rule` | Session, external | Deletes a rule or a PR status row. The tags and sections it gave stay. |
| `move_tag_rule` | Session, external | Moves a rule (or a row within its group) to `position`: the highest rule wins the section. |
| `set_status_rules` | Session, external | Makes the PR status group (open to main or master: To MEP, to staging: To staging, in production (its code is in main or master): Done, no PR: In progress), or changes it: `on`, `repos`, `sections` (also file into a section of the same name), `reset`, `delete`. |
| `rename_tag` | Session, external | Renames a tag everywhere: sessions, pipeline runs, your saved tags and the sections filed by tag. |
| `tune_session` | Session, external | Changes a session's `model`, `effort` or `permissionMode`. From a session, only one it started with `create_session`, and the permission mode only goes down. |
| `duplicate_session` | Session, external | Copies a session's conversation into a new session. From a session, only one it started with `create_session`. |
| `switch_account` | All | Moves a session to another Claude account, from its next message. Sub-agents, background work or a planned wake-up delay it until they end, unless the old account is at its limit. From a session, itself or one it started. |
| `launch_pipeline` | All | Launches a pipeline on a task now. |
| `delete_trigger` | All but a bot | Deletes a trigger. You are told and can restore it. |
| `move_to_section` | All but a bot | Files a session or a pipeline run in one of your sections. With `pipelineId` or `triggerId`, files a pipeline or a trigger in the sections of the Pipelines and Automations pages. |
| `list_section` | All but a bot | Lists what a section holds. With `of: "pipelines"`, a section of the Pipelines and Automations pages; `list_pipelines` and `list_triggers` also say the `section` of each. |
| `link_pull_request` | Session | Links a pull request to the session, by address or number, and watches it. |
| `notify` | Session, external | Sends a text to your Telegram chat. The reply comes back to the session. |
| `read_memory` | Session | Reads the memory of the project: a note by its name, those that speak of something, or their list. Offered to a session on another agent than Claude (which has its own tools) when "Share memory between agents" is on. |
| `save_memory` | Session | Writes a note in the memory of the project, signed with the agent's name. Refused in plan mode. Offered as `read_memory`. |
| `session_messages` | Session, external | Lists what was asked in a conversation, with the `seq` that names each message. From a session, its own or one it started with `create_session`. |
| `fork_session` | Session, external | Starts a new session from a conversation as it was before a message (`before`), or as it is now. Optional `prompt`. From a session, its own or one it started. |
| `rewind_session` | Session, external | Takes a session back before a message, with its files if `files: true`. `preview: true` only says what would go, `undo: true` takes the rewind back. From a session, only one it started. |
| `retry_session` | Session, external | Asks a session's last message again, with another `model` if given. From a session, only one it started. |
| `mark_unread` | Session, external | Marks a session as unread in the list: `sessionId`, else the caller's own. |
| `list_machines` | Session, external | Lists the other computers you linked, with their state and sessions. |
| `start_on_machine` | Session, external | Starts a session on a linked computer: `machine`, `cwd` (a folder there) and `prompt` are required. Never in a freer permission mode than the calling session's. |
| `install_mod` | All but a bot | Installs a mod of the catalogue (`entry`), or lists the catalogue when `entry` is left out. |
| `use_mac_apps` | Session | Asks you to turn on the Mac's apps for the session. Your yes only counts when given in Snowkite, at the Mac: not from a phone, Telegram or the Claude app. The session is then relaunched with those tools and goes on by itself. Each app is still asked for. Not offered to a run, a pipeline or a session on another agent. |
| `connect_tool` | Session | Asks you to connect a tool of the Tools page (Notion, Linear, Sentry...). Once you say yes, its sign-in opens in your browser; the session never sees a key. It is then relaunched with the tool. Figma and GitHub are connected from the Tools page. |
| `pin_session` | All | Pins a session (`sessionId`, else the caller's own) or a pipeline run (`runId`) at the top of the list, or unpins it (`pinned`). |
| `manage_section` | All | Makes (`create: true`), renames (`rename`), moves (`move`: `up` or `down`) or deletes (`delete: true`) a section of the list, found by name. Its sessions go back to "To sort". `of: "pipelines"` does it to a section of the Pipelines and Automations pages. |
| `pipeline_run` | All but a pipeline's own agents | Acts on a pipeline run: `action` is `stop`, `halt`, `continue` or `reopen`; `name` renames it. |
| `configure_mod` | All | Changes a mod's `name`, `icon`, `refresh` (seconds) or `refreshTrigger`. Its variables are never touched from here. |
| `answer_permission` | External | Answers what a session waits for: a permission with `allow`, `deny` or `always` (when offered), or a question with its answers. A request for keys can only be answered in Snowkite. |
| `send_file` | Session, bot | Sends a file to your Telegram chat by its absolute path, with an optional caption. The bot is optional when you have only one. |
| `rename_session` | All | Renames a session (`sessionId`, else the caller's own) or a pipeline run (`runId`). |
| `set_pending` | Session | Sets what the calling session leaves pending, one short line per item (8 at most), replacing the previous list: a PR to open, a key to provide. An empty list clears it. The lines show in the Status panel, under « Left pending ». |
| `show_result` | Session | Shows a result card in the thread: `items`, up to 8 screenshots, videos or HTML pages in a row, opened large on a click (two pictures of the same shape can be overlaid), and `checks`, commands already run: Snowkite shows how each really ended, its tests counted and its output. Without a screen, `checks` alone. One card a turn; the same `title` replaces it with a v2. Refused when there is nothing to see. |
| `finish_run` | Session | For a trigger's run only: says the task is done. The session closes at the end of the turn, and its conversation stays in Resume. Optional `quiet: true`: nothing for the user, the bots are not told this run finished (its files and an error still are). Anywhere else it returns an error. |
| `with_approval` | Session | Runs `run_trigger`, `launch_pipeline` or `create_trigger` for a trigger or a pipeline that has rights you gave it (permission rules, your Chrome, keys, another agent) or a freer permission mode than the session's. Snowkite asks for your yes each time, with its name and the arguments, whatever the mode. In an automation's run, no answer within the delay of the settings counts as a no. |
| `switch_browser` | Session | Switches the session to "My Chrome" (your real Chrome, the default) or to the shared browser, only when you asked for it. Claude Code always asks for your yes, whatever the mode: in Snowkite, on Telegram, or in the Claude app with Remote Control. Once approved, the session is relaunched with that browser at the end of its turn and goes on by itself. |

No tool switches a session off: do that from the interface. See [Sessions](sessions.md).

A session or a bot cannot set a trigger's rules (`allowedTools`) nor the triggers its runs may start (`mayStart`). Only the external program can.

## Places

`get_settings` also answers `places`: `max` (how many sessions may be alive at once, as of now), `forRuns` (how many of them runs of triggers and pipeline agents may take: 2 are kept for the sessions you open), `live` (how many are alive) and `setBy` (`settings` or `OFFICE_MAX_LIVE`).

`update_settings` changes `maxLive`, a whole number from 3 to 40, applied at once. A lower number stops nobody. It is refused while `OFFICE_MAX_LIVE` is set.

`create_trigger` and `update_trigger` change `atOnce`, a whole number from 1 to 20, for a webhook trigger.

A trigger's run and a pipeline's agent may read these numbers but not change them: `maxLive` and `atOnce` are refused from them. A value out of bounds is refused, never rounded.

## Short answers

A session and a bot's agent get short answers. The external program gets everything, indented, as its scripts expect.

### Lists

`list_triggers`, `list_pipelines` and `list_sessions` answer one short row per item, then a line that says how many are shown, what is left out and how to get it.

| List | A row holds | Filters |
|---|---|---|
| `list_triggers` | `id`, `name`, `enabled`, `kind`, `cron` (a cron trigger), `mayStart` (if any), `needsApproval` (if it does) | `name`, `cwd`, `enabled` |
| `list_pipelines` | `id`, `name`, `note` (if any), `needsApproval` (if it does) | `name`, `cwd` |
| `list_sessions` | `id`, `name`, `address` (if it has one), `state`, `cwd`, `waitsFor` (the kinds, if it waits) | `name`, `cwd`, `state` |

- `ids`: ids, or exact names in any case. Those are answered whole. Names that match nothing are listed, and it is an error when none matches.
- `name`: a part of the name. `cwd`: that absolute folder or one below, through a symlink or not. `enabled`: `true` or `false`. `state`: `starting`, `work`, `perm` (waits for an answer), `wait` (turn done), `done` or `error`.
- `full`: for the external program only, which gets whole rows by default: `false` gives it the short ones. A session and a bot's agent get whole rows with `ids` only, so that reading one item does not bring the whole list with it.

### Changes

An agent of a pipeline can recruit others during a run: give it `recruit` in `members`, for example `{ "max": 4, "models": ["sonnet", "opus"], "agent": "developer" }`. It looks around, splits the work and decides how many it takes, without asking you. They get its folder, its account and its rights, never more, and what comes next waits for all of them. Their places count in the 12 agents of a pipeline. `null` takes that right away; left out, it is kept.

`create_trigger`, `update_trigger`, `create_pipeline` and `update_pipeline` answer the `id`, the `name` and what changed, not the whole object:

- A new trigger: `changed` holds what differs from the default, with its folder and permission mode.
- A new pipeline: its folder, permission mode and agents' names.
- An update: `changed` holds the new values. For a pipeline's `members` it says who was added, who was removed, which fields of whom changed and, when agents changed places, their new `order`.
- A value of more than 200 characters is given by its length, such as `(1,500 characters)`.

Before changing a value made of parts (a trigger's `restrict`, a pipeline's `members`), read the whole one with `ids`.

## A shorter list on OpenCode

A session on OpenCode does not start with all the tools above. It has the ones every session uses, those its trigger or pipeline allows, and `find_tools`, which adds the others by name when the session needs them. `find_tools` runs without asking, as it only changes the list. Each tool it adds is then asked, allowed or denied under its own name. Every other caller gets the whole list.

Why: OpenCode sends the schema of every tool with each request. The first request is about 22,200 tokens with the whole list and 9,800 with the short one (estimated on OpenCode 1.19.6, without the browser tools).

## Scripts

A [script](automations.md#scripts) is a command Snowkite runs itself, with your user's rights and no permission prompt. No tool writes one: not a session's, not a bot's, not the external program's. Only you do, in Snowkite.

`list_triggers` and `list_pipelines`, asked for [whole](#short-answers), show the scripts there are. A tool may give one back exactly as shown, never another. A trigger's `script` left out is kept. A script step left out of a pipeline's `members` is removed, as long as no step waits for it.

| Tool | What is refused |
|---|---|
| `create_trigger` | Any `script`. |
| `update_trigger` | A new, changed or removed (`null`) script. Another folder for a trigger whose script has no folder of its own, as that would move the command. From a session or a bot, a trigger that has a script also keeps its message, folder, pipeline and permission mode, and a trigger cannot be changed to launch a pipeline that has a script step. |
| `create_pipeline` | Any script step. |
| `update_pipeline` | A new or changed script step, or any other field of one: give it back by its name, as shown. Leaving out a script step that another step waits for. Another folder for a pipeline with a script step that has no folder of its own. |
| `pipeline_send_back` | Sending a script step back: it runs again by itself after a KO, or you run it again. |
| `start_pipeline_agent` | Starting a script step, unless it waits for the lead. |

Scripts you wrote still run: `run_trigger` and `launch_pipeline` start them like anything else.

## Settings reachable over MCP

`language`, `theme`, `pet`, `festivals`, `officeLife`, `notifications`, `autoTag`, `autoTagRule`, `remoteByDefault`, `model`, `effort`, `idleCompact`, `timeFormat`, `timestamps`, `turnDuration`, `detailedActions`, `reduceMotion`, `windowStyle`, `customStyleId`, `wallpaper`, `wallpaperVersion`, `panelOpacity`, `aquarium` (the banner), `banner`, `bannerPlace`, `bannerMod` (a mod in the banner), `appIcon` (the icon in the Mac’s Dock), `sessionLayout`, `tabsBySection`, `quietTabs`, `restoreTabs`, `tagColors`, `copyOnSelect`, `promptSuggestions`, `isolate`, `autoPip`, `railShortcuts`, `railHidden` (the pages taken off the rail), `modSort`, `railMods` (6 mods at most), `automataPaused` (never from an automation's run) and `tagRules` (the rules, as a whole: the tools above are simpler).
