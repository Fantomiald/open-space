# Environment variables

[Français](settings.fr.md) · [Guide index](README.md)

Snowkite reads these variables once, when the server starts (`server/common/src/base/config.rs`). Change one, then restart Snowkite.

| Variable | Default | Effect |
|---|---|---|
| `PORT` | `4848` | The server's port. |
| `OFFICE_HOOKS_PORT` | `PORT` + 1 | A port that only answers webhooks, to put behind a tunnel. See [Automations](automations.md). |
| `OFFICE_MODS_PORT` | `PORT` + 2 | The port the mods' pages are served on, each under `<mod>.localhost`. See [Mods](mods.md). |
| `OFFICE_ROOTS` | the folders chosen in the page | The folders sessions may work in, separated by `:` on macOS and Linux, `;` on Windows. `~` is expanded, and a folder that does not exist is dropped. When set, the page cannot change them. |
| `OFFICE_DIR` | `~/.open-space` | Where Snowkite keeps its data: sessions and their logs, and the files the other pages name under `OFFICE_DIR`. |
| `OFFICE_MAX_LIVE` | `12` | The most `claude` processes alive at once. Set, it wins over **Settings > Sessions > Live sessions**. See [Sessions](sessions.md). |
| `OFFICE_SEAT_WAIT_MINUTES` | `120` | How many minutes an automation's run or a pipeline agent waits for a place when they are all taken, before it fails. |
| `OFFICE_IDLE_MINUTES` | `30` | After this many minutes, a waiting session releases its process. |
| `OFFICE_ENV_PASSTHROUGH` | none | Extra environment variable names handed to `claude`, separated by commas (for example `GH_TOKEN,AWS_PROFILE`). A name that is not a valid variable name, or that starts with `ANTHROPIC_`, is ignored. |

The numeric variables (`PORT`, `OFFICE_HOOKS_PORT`, `OFFICE_MODS_PORT`, `OFFICE_MAX_LIVE`, `OFFICE_SEAT_WAIT_MINUTES`, `OFFICE_IDLE_MINUTES`) must be positive whole numbers. Any other value falls back to the default, or for `OFFICE_MAX_LIVE` to the number of the Settings page.

## Keep the computer awake

**Settings > General > Keep the computer awake** prevents sleep while a session works. On a Mac, **Even with the lid closed** does it with the lid shut too, except on battery under 20%. macOS keeps this for administrators: it asks for your password once, and Snowkite writes `/etc/sudoers.d/snowkite-lid`, which allows only this setting's `pmset` commands and its own removal. Turning the setting off deletes that file. Sleep comes back as soon as nothing works, or if Snowkite stops. A Mac working with its lid closed gets warm: not in a bag.

## Live sessions

Without `OFFICE_MAX_LIVE`, the limit is chosen in **Settings > Sessions > Live sessions**: 3 to 40, `12` by default, applied without a restart. Lowering it stops no session. The variable, when set, wins and has no upper bound. 2 places are kept for the sessions you open. A live session takes about 500 MB of memory (an estimate). See [The limit on active sessions](sessions.md#the-limit-on-active-sessions).

## The keys vault

The desktop app passes two variables to the server it starts: `OPEN_SPACE_VAULT` (the path of `keys-vault.json` in the app's own folder) and `OPEN_SPACE_VAULT_STORAGE` (`keychain`, `windows` or `linux`). Both are empty when there is no vault (no desktop app, or Linux without a keyring). Do not set them yourself. See [Secrets](secrets.md).

The app also has the system seal Snowkite's own secret, the one that lets a browser of this computer in: it is in `secret.sealed` under `OFFICE_DIR`, no longer in clear in `secret`. Without the app (`npm start`) or without a keyring, it stays in the `secret` file, readable by your account only. A server started without the app beside a sealed secret uses one of its own: going from one to the other, a browser of this computer opens the printed link again. Phones and linked computers stay linked. If the keychain refuses to open the secret, nothing is replaced: Snowkite starts with a temporary one, says so in **Settings › Logs**, and finds the real one again once the keychain opens.

## The agents' browser

`OFFICE_CHROME` (read in `server/drivers/src/browser/`, not in `server/common/src/base/config.rs`) is the path of the Chromium browser Snowkite launches for agents. When it is set and the file does not exist, no browser is found. When it is not set, Snowkite takes the first one installed among Google Chrome, Chromium, Microsoft Edge and Brave.
