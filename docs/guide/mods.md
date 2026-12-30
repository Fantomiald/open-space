# Mods and dashboards

[Français](mods.fr.md) · [Guide index](README.md)

A mod is a small floating window in Snowkite, written by one of your agents: your Claude costs this week, a pomodoro timer, the sessions waiting for you. A dashboard lays several mods out on a grid.

In the app, a mod is drawn by the web view of your system. On Linux that needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) and X11: on a Wayland desktop with XWayland, Snowkite draws its window through X11 to show mods. Where one is missing, the mod's panel says which, and the rest of the app works. On Windows it needs the WebView2 runtime.

## Making a mod

1. Click the **Mods** button.
2. Under **New mod**, describe the mod you want, then **Create**.
3. An agent writes it in a session. While it works, the window shows "Being built…" and **Show the session** opens that session. The window fills in once the agent is done.

You can also ask for one in any Claude Code session, in your own words ("make me a mod that shows my open pull requests"). The agent makes it with `create_mod`, through the [MCP server](mcp.md): it shows in the Mods panel, and the agent says what it shows and where to find it.

## Moving a Claude Code mod

Claude Code has mods of its own: plugins that draw a pane in the terminal. They are not listed in the Mods panel, and Snowkite does not draw their panes. Ask a session to make yours a Snowkite mod: it writes a new mod with the same content, and leaves the old folder until you say otherwise. A page cannot do everything a plugin does: hooks on tool calls or prompts, themes, the status line and toasts stay in Claude Code.

## Managing a mod

In the Mods panel, each mod has:

- **Edit**: opens the session that writes it, to ask for a change.
- **Settings**: its name, description, icon, how often it refreshes by itself, and its environment variables.
- **Delete**: moves its folder to the Trash, after **Confirm**.

A mod's window has a ↻ button. It reloads the page, or, when the mod is tied to a trigger, runs that trigger again and then reloads. Refreshing by itself (never, or every 1, 5, 15, 30 or 60 minutes) only reloads, and only while the window is open and unfolded.

When a file in a mod's `data/` folder changes while its window is closed, Snowkite shows a "!" on the Mods button.

## Variables

A mod's page can need a key or a setting, such as an API key. You fill these in the mod's **Settings**, under **Environment variables**. Snowkite keeps them in its keys vault with the scope "this mod" (without a vault, in `mods-env.json` under `OFFICE_DIR`), outside the mod's folder: the agent that writes the mod never sees their values, and only the mod's page gets them.

## A mod that changes a file

A mod can hold a real form on a file outside its own folder, a settings file for example. Its `mod.json` names each file, one by one (10 at most). Ask the agent that writes the mod for it.

The first time, the mod's window shows, in place of the page, the real path of each file (links followed) with what the mod says it is. Nothing is read or written before you answer:

- **Allow**: the mod may read and change these files, without asking again. A file another program reads can change what that program does. The mod's page may also call web addresses, so what it reads can leave your computer.
- **Not now**: the page shows without access to the files.

To allow later or take your yes back, open the mod's **Settings**, under **Files**. You are asked again when a path changes, or when a link leads somewhere else. A file that changed since the page read it is not written over.

A mod can never open Snowkite's own folder (other mods included), anything in `.ssh`, `.gnupg`, `.aws`, `.git`, `.claude`, `.codex`, `LaunchAgents` or `LaunchDaemons`, `.env` files, `.claude.json`, `.mcp.json`, `snowkite.json`, `.gitconfig`, shell start files, `~/.config/git`, `systemd`, `autostart`, `fish`, `environment.d` and `powershell` under `~/.config`, `~/.local/share/systemd`, executable files or folders. No list can name every sensitive file: read the path before you allow it.

## A mod that starts a trigger

A mod can name one of your triggers. Its page then asks to start it, and Snowkite asks you each time ("Start ...?") before it runs.

## A mod that launches a pipeline

A mod can also name one of your pipelines. Its page asks to launch it on a task, a ticket for example: Snowkite shows you the task and asks you to confirm. The mod then follows the steps of the run live.

## Dashboards

A dashboard is a grid of your mods. Make one with **New dashboard**, then **Add a mod**. Drag a mod by its title to move it, pull its corner to resize it. **Take off** removes a mod from the dashboard. Deleting a dashboard keeps its mods.

## Where mods live

Each mod is a folder under `OFFICE_DIR/mods`, with a `mod.json` and an `index.html`. Snowkite serves the pages on their own port (`OFFICE_MODS_PORT`, see [Settings](settings.md)), each mod under its own `<id>.localhost` address.

## Writing a mod by hand

The rules an agent follows to write a mod are in [`public/mod-kit/GUIDE.md`](../../public/mod-kit/GUIDE.md), in French. Snowkite copies that file as the `CLAUDE.md` of the mods folder, so every session writing a mod reads it.
