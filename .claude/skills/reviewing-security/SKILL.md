---
name: reviewing-security
description: Use before opening or merging a Snowkite PR that touches a client message, an MCP tool, a setting, a permission mode, an agent (ACP, workers), a folder or worktree, a file of OFFICE_DIR, or relayed text (thread, handoff, push, Telegram). Reads the PR as an attacker would: who can call what, what runs code, what reads keys.
---

# Snowkite security review

Snowkite runs code on someone's computer, with their accounts. A hole here gives away a shell, or the keys of all their bots. Read the rules of `CLAUDE.md` first (security, folder trust, network): this review checks that a PR keeps them.

Read the branch's whole diff (`git diff origin/main...HEAD`), not only the files the description names. For each point, open the code: never conclude from a function's name.

## 1. Who can call what

For every new client message (`shared/protocol.ts`), MCP tool (`server/src/mcp/`), parameter of an existing tool or setting (`Preferences`), fill this table in your review:

| Caller | Where it is decided | Can it? |
|---|---|---|
| The computer's page (master cookie) | `server/src/web/security/`, keys and secrets in `server/common/src/base/secrets.rs` | |
| A linked device, limited access | allow list of `server/src/devices/linked/device_scope.rs` | |
| A linked device, full access | `devicePermissions.full` | |
| A session, through MCP (caller `session`) | `audienceOf`, the tool's `for:` | |
| A bot (caller `messenger`) | same | |
| An external program (`mcp-key`) | same | |

A parameter that runs code or decides how it runs belongs to the page and the external program only: agent or `provider`, `permissionMode`, `allowedTools`, a command line, a folder, a browser, `mayStart`. A session and a bot never set it, except the agent of a session a session starts (`create_session`, see `docs/ARCHITECTURE.md`; never from a run, a pipeline or a bot), and a session started by a session never gets a looser mode than the one that started it. Look for the same parameter on the neighbouring tools: a guard on `create_trigger` must also be on `create_session`.

## 2. Modes and permissions

- Never `bypassPermissions` nor `dontAsk`. For a third-party agent (ACP), no mode that skips the prompts: refuse it by name (yolo, bypass, full-access, dangerously…) and by effect. A config that lets everything through (`* allow`) is a yolo.
- Never trust text the agent produced to grant a permission: a call's title, a file name or a `rawInput` do not prove a call is an MCP tool. Judge an action by its kind (edit, delete, move, execute) and by the list of servers actually handed to the session.
- Plan mode refuses every write and every command, whatever the call is named. A mode changed during a turn takes effect at once, not at the next turn.

## 3. Folders and trust

- Every path from the client or an agent goes through `server/common/src/files/guard/paths.rs` (realpath, roots).
- Every folder that runs code (hooks, `.mcp.json`, an agent's config such as `opencode.json`) waits for the user's word (`server/common/src/files/guard/trust.rs`). A worktree, a branch or a moved session goes through that check again: a branch brings its own config.

## 4. Key files and secrets

- The secret files of `OFFICE_DIR` are listed in one place (`hidden_files`, `server/src/app/areas/mcp.rs`). A new secret file goes there, or into the vault.
- A path comparison normalises `~`, `$HOME`, case and links. A read an agent makes without asking for permission is a risk; if the PR accepts it, `docs/ARCHITECTURE.md` says so, with the exact list of files.
- No secret in `settings.json`: sessions can read it. No secret in an error message or in the stderr tail shown to devices.

## 5. Relayed text

Text an agent produced and that is fed somewhere else (handoff between agents, push notification, Telegram, summary) must not be able to pass for another speaker, such as a line "User: …". Quote or indent what it contains.

## 6. Network

The server makes no outgoing call beyond the exceptions in `CLAUDE.md`. A new `fetch` or network dependency is a hole until `CLAUDE.md` adds it.

## 7. The proof

Every guard added or touched has a test. Prove it can fail:

1. Break the guard.
2. Run the test: it must go red.
3. Restore, then run it again.

A test that stays green without the guard proves nothing. A green CI is not a review.

## What you hand back

A list sorted by severity (critical, high, medium, low). For each point, give:

- `file:line`;
- the caller involved;
- a concrete scenario, from the input to the damage;
- the code excerpt that proves it;
- the fix;
- the missing test.

Keep what you verified apart from what is plausible. A sound area gets one line.
