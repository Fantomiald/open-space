# Discord and Slack bots

[Français](discord-slack.fr.md) · [Guide contents](README.md)

A bot of your own tells you what happens and lets you answer from Discord or Slack, like [the Telegram one](telegram.md): same messages, same buttons, same agent. Snowkite connects out, without a public address, and only once a bot is added.

## Link Discord

1. On [discord.com/developers/applications](https://discord.com/developers/applications), click **New Application** and name it.
2. On the **Bot** page, click **Reset Token** and copy the token. No privileged intent to turn on.
3. In Snowkite, open **Settings > Automations and connections**, pick **Discord** and paste the token.
4. Click **Add to a server** and pick a server of yours. If you need one, create it in Discord, just for you.
5. Click **Open the chat**, then send the bot the code shown, in a direct message.

## Link Slack

1. In Snowkite, open **Settings > Automations and connections**, pick **Slack**, then **Create the app in Slack**. The form is prefilled: pick your workspace and click **Create**. A workspace admin may have to approve it.
2. On the **Install App** page, install the app and copy the `xoxb-…` key.
3. On the **Basic Information** page, under **App-Level Tokens**, create a key with the `connections:write` scope and copy it (`xapp-…`).
4. Paste both keys in Snowkite, open the chat with the app and send it the code shown.

Only the chat that sends the code drives the bot. The code holds for 15 minutes. The keys stay on this computer and are never shown again.

## What differs from Telegram

| | Discord | Slack |
|---|---|---|
| Write to a session | Reply to the bot's message | Reply in the message's thread |
| Commands | `/sessions`, `/run`… | `/snowkite sessions`, `/snowkite run`… |
| Files a session sends | 10 MB at most | 50 MB at most |
| Give a key | A button opens a form | A button opens a form |

Never give a key in a message: a Discord or Slack bot cannot delete yours.

## Problems

- **Token refused**: on Discord, do **Reset Token** again and paste the new one. On Slack, check both keys and the `connections:write` scope.
- **Discord does not let you write to the bot**: you must share a server with it, and accept direct messages there.
- **No answer from the service**: it reconnects by itself.

Deleting the bot in Snowkite stops the messages. The bot or app stays at Discord or Slack: delete it there too.
