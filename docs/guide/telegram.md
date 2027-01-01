# Telegram bots

[Français](telegram.fr.md) · [Guide index](README.md)

A Telegram bot you create tells you when a session needs you, with buttons to answer, when it is done, and sends you its files. You can also write to it in plain words. Snowkite only reaches Telegram once you add a bot. For Discord and Slack, see [Discord and Slack bots](discord-slack.md).

## Adding a bot

1. In Telegram, open @BotFather and send `/newbot`. It asks for a name, then a username ending in `bot`.
2. Copy the token it gives you (a long string like `123456789:AAH…`).
3. In Snowkite, open **Settings > Automations and connections**, click **Telegram** (or **Add a bot**) and paste the token.

The token stays on this computer, in `messengers.json` under `OFFICE_DIR`, readable by your account only. It is never shown again. You can add 10 bots at most.

## Linking your phone

Snowkite links a bot to one chat only: your private chat with it. Groups and channels cannot be linked, as anyone in them could read your sessions and answer their permissions.

A new bot is linked to no chat. Scan the QR code with your phone and tap **Start**. Without the QR code, send the bot the message shown in Snowkite: `/start <code>`, with a 6-digit one-time code. Only the chat that sends this code drives the bot. Every other chat is ignored. A group or a channel that tries to link gets a short refusal, and the code it showed is replaced.

If you had linked a group with an earlier version, Snowkite unlinks it: it gets no more messages or buttons, nothing sent or tapped there is acted on, and the bot shows as not linked in Snowkite. Link your private chat with the new code. A private chat linked before keeps working.

**Link another phone** makes a new code. **Send a test** checks the bot writes to you.

## What the bot tells you

Snowkite looks at the sessions every 2 seconds and tells each linked bot about the sessions it follows:

- a permission, with **Allow**, **Deny** and **Always** buttons;
- a question, with a button per option. You can also reply to the message with your own answer;
- a request for keys: only a notice. Keys are given in Snowkite, never in Telegram;
- the files a session sends;
- a session that stops on an error;
- a session that finishes its turn, with its last words. Not a run that ended with `finish_run` and `quiet`: it has nothing for you.

Nothing is cut. A text too long for one Telegram message comes as several, numbered 1/3, 2/3, 3/3, about one per second. A permission shows all of it, exactly as written: the whole command, or the lines a file write or edit changes. Its buttons are under the last message, which is sent only once the others arrived. If one does not arrive, there is no **Allow**: answer in Snowkite. A text that would take more than 8 messages comes as a file, with the buttons in the message under it. When the agent does not give the change it asks for, the bot says so and only offers **Deny**.

A link a session writes as `[label](https://…)` shows as its label, which you tap to open it.

When you answer in Snowkite, the buttons in Telegram are taken off.

A bot follows:

- the runs of the triggers that name it (**Tell** in the trigger). It says when they are done if the trigger has **Tell when done** on;
- the sessions it started, and those you replied to or whose question you answered from the chat, unless Remote Control is on for them (the Claude app already shows those). It says when they are done, even when their trigger has **Tell when done** off;
- every session, when **Every session** is on in the bot's settings;
- a session you chose with `/follow`, and not one you dropped with `/unfollow`.

An agent of a pipeline, its lead included, never waits unheard. When it waits for a permission, an answer or a key, every linked chat gets the same message as for a session it follows, even if no rule above covers it, and nothing else of that agent: not the end of its turns, not its files. `/unfollow <name>` silences it. As above, a bot leaves alone one you wrote to, or whose question you answered, while Remote Control is on for it. A pipeline on a linked computer is not included: that computer's own bots tell you about it.

## Writing to a session

Reply to one of the bot's messages to write to its session. Files you attach go with it, 20 MB at most each. The bot then tells you the session's next answer when its turn ends, unless Remote Control is on for it.

## Commands

| Command | What it does |
|---|---|
| `/sessions` | Who does what: name, state, folder, trigger, `RC` when Remote Control is on. |
| `/run <trigger> [text]` | Starts a trigger. The text, if any, is passed like a webhook body. A cron trigger starts even while its previous run still works. |
| `/new <folder> <task>` | Starts a session in one of your folders, with Remote Control. |
| `/stop <name>` | Interrupts what a session is doing. It stays open. |
| `/remote <name>` | Turns Remote Control on for a session. |
| `/follow <name>` | Tells you about a session. |
| `/unfollow <name>` | Stops telling you about a session. |
| `/reset` | Forgets the conversation with the agent. |
| `/help` | Lists the commands. |

Without a name, `/run`, `/new`, `/stop` and the others list what you can pick.

## Plain words

Anything else goes to a small agent: a `claude -p` of its own, Haiku by default. You can change its model in the bot's settings (**Agent model**), or just ask it in the chat ("switch to opus"): it takes haiku, sonnet or opus from your next message on, and keeps the conversation. Its only tools are Snowkite's MCP server. It can list sessions, write to them, stop them, put them to rest, turn Remote Control on, start sessions and triggers, and send you files. It never answers a permission or a question: you do that with the buttons. It keeps its conversation from one message to the next, until `/reset`.

## Problems

The bot shows a problem in Snowkite when:

- Telegram refuses the token: copy it again from @BotFather (`/mybots`, then API Token) and use **New token**;
- another program already reads the same bot: stop it, or make a bot just for Snowkite;
- Telegram does not answer: it picks up on its own.

Deleting the bot in Snowkite stops the messages. The bot stays on Telegram: delete it with @BotFather.
