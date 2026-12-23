# Sessions on another computer

[Français](machines.fr.md) · [Guide index](README.md)

Run sessions on a second computer (a VPS, a Mac mini, the office PC) and follow them from your own Atrium. They go on when your computer sleeps or is switched off.

Two words are used here:

- **your computer**: where you look at Atrium.
- **the machine**: the other computer. It runs its own Atrium, with no screen needed.

The two talk over [Tailscale](https://tailscale.com), a private network between your devices: no port to open on your router or firewall. Keys and accounts stay on each computer, nothing is copied.

> Linking gives your computer a terminal on the machine and its files, as much as an SSH session: Atrium does not show it the machine's keys and accounts, but that terminal can go and read them. Link only your own computers. The machine gets nothing of your computer: no access, no key, no session.

## What you need

- A machine with Linux or macOS. The Linux commands below are for Debian and Ubuntu.
- Atrium on your computer.
- Tailscale on both, signed in to the same Tailscale account.
- An account for the agent the machine will run: [Claude Code](https://code.claude.com/docs) here.

Pick your case: [Linux](#a-linux-machine), [a Mac with the app](#a-mac-with-the-app) or [a Mac without the app](#a-mac-without-the-app). Then [link the two](#link-the-two).

## A Linux machine

Connect to it with SSH, **directly as the user who will run Atrium**: not as `root`, and not through `su` or `sudo -u`, or the `systemctl --user` commands below will not find your session.

### Only have `root`?

A new server often comes with `root` alone. Connected as `root`, create the user:

```bash
apt-get update && apt-get install -y sudo
adduser atrium
usermod -aG sudo atrium
install -d -m 700 -o atrium -g atrium /home/atrium/.ssh
install -m 600 -o atrium -g atrium /root/.ssh/authorized_keys /home/atrium/.ssh/authorized_keys
```

`adduser` asks for a password, which `sudo` will ask you for: press Enter at its other questions, then `y`. The last two lines let you in with the SSH key you use for `root`: skip them if you connect with a password. Then type `exit` and connect again as `ssh atrium@<address of the server>`. If the connection drops on the way, `passwd atrium` sets the password again.

### 1. Git, build tools and Node.js

Atrium needs Node.js 22.18 or later. The one in Debian and Ubuntu's own packages can be too old, so this takes Node 24 from [NodeSource](https://github.com/nodesource/distributions).

```bash
sudo apt-get update
sudo apt-get install -y git build-essential python3 curl
curl -fsSL https://deb.nodesource.com/setup_24.x | sudo -E bash -
sudo apt-get install -y nodejs
node --version
```

The build tools are needed to compile the terminal. On another distribution, install the same tools and [Node.js](https://nodejs.org/en/download) with its package manager.

### 2. Claude Code

```bash
curl -fsSL https://claude.ai/install.sh | bash
```

Close the SSH connection and open it again, so that the `claude` command is found. Then sign in:

```bash
claude auth login
```

It prints an address. Open it in the browser of your computer, sign in, and paste the code it gives back into the terminal. `claude auth status` says whether it worked.

### 3. Your projects

Sessions on the machine work on the machine's own files. Put your repositories in `~/projects`, and tell git who you are:

```bash
git config --global user.name "Your Name"
git config --global user.email "you@example.com"
mkdir -p ~/projects
git clone https://github.com/you/your-project.git ~/projects/your-project
```

Git must work there without asking you anything: `git pull` must not stop on a password or a key passphrase, because the service below has nobody to type it. Use a key without a passphrase (a deploy key with few rights is a good choice) or a credential helper.

### 4. Tailscale

```bash
curl -fsSL https://tailscale.com/install.sh | sh
sudo tailscale up
sudo tailscale set --operator=$USER
```

`tailscale up` prints an address to sign in with. The last command lets your user publish Atrium's address without `sudo`.

Then, in the Tailscale admin console:

1. In [DNS](https://login.tailscale.com/admin/dns), turn on MagicDNS, then **HTTPS Certificates**. The names of your machines then appear in public certificate logs.
2. In [Machines](https://login.tailscale.com/admin/machines), open the menu of the machine and choose **Disable key expiry**, or it will drop off your network after some months.

### 5. Atrium

```bash
cd ~
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci
npm run build
```

Count about 1.5 GB of disk. Run `npm ci` as written: with `--ignore-scripts`, the terminal does not work on Linux. A warning of npm about install scripts is expected.

### 6. Keep it running

A **service** is a program Linux starts by itself and restarts if it stops. This block writes one for Atrium, in your own account, and starts it. Paste it whole:

```bash
mkdir -p ~/projects ~/.config/systemd/user
cat > ~/.config/systemd/user/atrium.service <<EOF
[Unit]
Description=Atrium

[Service]
WorkingDirectory=$HOME/open-space
ExecStart=$(command -v node) server/index.ts
Environment=PATH=$HOME/.local/bin:$(dirname "$(command -v node)"):/usr/local/bin:/usr/bin:/bin
Environment=OFFICE_ROOTS=$HOME/projects
Restart=always
KillMode=mixed

[Install]
WantedBy=default.target
EOF
systemctl --user daemon-reload
systemctl --user enable --now atrium
sudo loginctl enable-linger $USER
```

The last line matters: without it, Atrium stops when you close SSH and does not start after a reboot.

`OFFICE_ROOTS` is the list of folders sessions may work in, separated by `:`. The folders must exist. There is no screen to choose them on, so set them here.

The service does not read your shell's settings (`.bashrc`). A variable a session needs goes in the file as another `Environment=` line, and its name in `OFFICE_ENV_PASSTHROUGH` (see [Environment variables](settings.md)). After changing the file, run `systemctl --user daemon-reload`, then `systemctl --user restart atrium`.

| To | Run |
|---|---|
| See whether it runs | `systemctl --user status atrium` |
| Read what it says | `journalctl --user -u atrium -n 50` |
| Stop it | `systemctl --user stop atrium` |
| Start it again | `systemctl --user start atrium` |

Now [link the two](#link-the-two).

## A Mac with the app

1. Install Atrium on that Mac, install Claude Code and sign in, install Tailscale and sign in.
2. In **Settings › Folders and notes**, choose the folders sessions may work in.
3. In **Settings › Devices**, turn Tailscale on (**Remote access**). Do what it asks until it says **Ready**.
4. Add Atrium to **System Settings › General › Login Items**, so it opens after a restart. To come back after a power cut with nobody there, the Mac must also log in by itself.
5. Keep the Mac awake: in **System Settings › Energy** (or **Battery**, under **Options**), stop it from sleeping when the display is off.

Closing the Atrium window keeps the sessions running. Quitting the app stops them, and the machine is offline until you open it again.

To link it, use **Settings › Devices › Link a device › Give access to this computer** there instead of the commands below: it shows an address to paste on your computer, then the same 6 digits to compare, and you choose **Yes, allow**.

## A Mac without the app

For a Mac you only reach with SSH. You need Git (`xcode-select --install`), [Node.js](https://nodejs.org/en/download) 22.18 or later, Claude Code signed in, and Tailscale signed in with HTTPS certificates on (see [step 4](#4-tailscale) for the admin console; on a Mac, `--operator` is not needed).

On macOS, Claude Code keeps its sign-in in the Keychain, which is locked in an SSH session. Sign in from a Terminal on the Mac itself, or run `security unlock-keychain` first.

```bash
cd ~
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci
npm run build
```

Then give it to `launchd`, which starts it when you log in and restarts it if it stops:

```bash
mkdir -p ~/projects ~/Library/LaunchAgents
cat > ~/Library/LaunchAgents/local.atrium.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>local.atrium</string>
  <key>ProgramArguments</key>
  <array><string>$(command -v node)</string><string>server/index.ts</string></array>
  <key>WorkingDirectory</key><string>$HOME/open-space</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>$HOME/.local/bin:$(dirname "$(command -v node)"):/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
    <key>OFFICE_ROOTS</key><string>$HOME/projects</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>$HOME/Library/Logs/atrium.log</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/atrium.log</string>
</dict>
</plist>
EOF
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.atrium.plist
```

The first start can take a few tens of seconds. The user must be logged in on the Mac: turn on automatic login if it must come back alone after a restart, and keep it from sleeping.

| To | Run |
|---|---|
| See whether it runs | `launchctl print gui/$(id -u)/local.atrium` |
| Read what it says | `tail -n 50 ~/Library/Logs/atrium.log` |
| Restart it | `launchctl kill SIGTERM gui/$(id -u)/local.atrium` |
| Stop it | `launchctl bootout gui/$(id -u)/local.atrium` |
| Start it again | `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.atrium.plist` |

## Link the two

On a machine with no screen, `npm run machine` does what **Settings › Devices** does. Atrium must be running there. In an SSH session on the machine:

```bash
cd ~/open-space
npm run machine -- on
```

`npm run machine` answers in the language of your SSH session (its `LANG`): French if it is French, English otherwise. It says `Remote access is ready: https://<machine>.<your-network>.ts.net`. If something is missing, it says what and how to fix it: do that, and run it again. Then:

```bash
npm run machine -- link
```

It prints an address, good for 2 minutes and only once.

1. On your computer, open **Settings › Devices › Link a device › Drive another computer**, paste the address and choose **Continue**.
2. Both sides show 6 digits. Check that they are the same.
3. In the SSH session, answer `y`.

The machine shows **Online** in Settings. You can rename it there. One machine can be linked for now.

Keep the address to yourself while it is good: whoever uses it first asks to be linked, and only your `y` lets them in.

## Using it

In a new session, a choice beside the folder offers **This computer** or the machine. On the machine, the folders, recent folders, conversations, branches, models, modes and agents offered are the machine's.

The machine has its own [limit of live sessions](sessions.md#the-limit-on-active-sessions), 12 by default, and those you start from your computer count in it. It is set on the machine: **Settings > New sessions > Live sessions** where it has the app, else `OFFICE_MAX_LIVE` ([Environment variables](settings.md)).

Its sessions are in your list with a badge. The thread, terminal, Git panel (commit, push and pull requests, with the machine's GitHub), files, branches and agents' browser work as usual, on the machine: files you attach are sent there. The browser needs Chrome or Chromium on the machine (on Debian, `sudo apt-get install -y chromium`; on Ubuntu, take [Google Chrome](https://www.google.com/chrome/), its own `chromium` is a snap).

**When the connection drops**, the sessions go on over there. Atrium says the machine is offline, and what you type stays in the field. When it is back, the thread catches up, with nothing missing nor doubled. If the machine restarted meanwhile, or the cut lasted more than five minutes, and a message had not reached it for sure, Atrium says so and puts the text back in the field instead of sending it late or twice.

**When your computer is off**, the sessions go on too. A permission or a question waits for you there. Notifications come from your computer, so you get them only while it is on and awake.

## On your phone

A phone linked to **your computer** (not to the machine) sees the sessions of the machine in the same list, with their badge. It can do on them what it can do on your computer's sessions, set in **Settings › Devices › What phones can do**, and never more than your computer can do on the machine. Adding a machine, or linking another computer to yours, is done on the computer only, even for a phone with full access.

Its notifications name the machine. They have no **Allow** nor **Deny** button: open the app to answer. The machines themselves are managed from your computer only.

## What does not work there yet

| Not from your computer | Why, and what to do |
|---|---|
| The machine's settings, allowed folders, sign-ins and accounts | They belong to the machine. Change them there. |
| Saved keys and other accounts | They stay where they are. When a session of the machine asks for a key, you can paste one for that session only. |
| The Mac apps | They are turned on, agreed to and seen at that Mac only. A session you turned them on for there can still get your messages from here. |
| Pipelines, automations, messaging bots, tools, mods, notes, costs, logs, updates | A linked computer is not given them. |
| Search inside conversations | ⌘K finds the machine's sessions by name, machine, tags and folder. |
| Open in an editor, show in Finder, Remote Control | They act on a screen you are not in front of. |
| A terminal in your own terminal app | A session of a machine opens the built-in terminal. |
| A published page with several files | Its single stored copy is shown. |
| A second machine, or the machines of the machine | One machine for now, and no chain from one to the next. |

## Updating

Update both computers. The two versions may differ a little; when they differ too much, **Settings › Devices** says which side to update, and its sessions are not shown until you do.

Do it when no session of the machine is working: a restart stops the turn under way, with the terminals and whatever the sessions started. The conversations are kept: write to a session and it resumes.

On Linux:

```bash
cd ~/open-space
git pull && systemctl --user stop atrium && npm ci && npm run build && systemctl --user start atrium
```

On a Mac without the app:

```bash
cd ~/open-space
git pull && { launchctl bootout gui/$(id -u)/local.atrium || true; } && npm ci && npm run build && launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.atrium.plist
```

If SSH drops or a step fails on the way, Atrium may stay stopped: run the same line again. The Mac app updates itself.

## Unlinking

Either side can do it, and it takes effect at once.

- **From your computer**: **Settings › Devices**, the machine’s “⋯” menu, **Remove**. Its sessions leave your list and go on over there. If the machine is offline, it cannot be told: unlink your computer on the machine too.
- **From the machine**: `npm run machine -- list` shows the linked computers, `npm run machine -- revoke <name>` unlinks one. With a screen, **Settings › Devices**. Do this if you lose your computer, then change the keys and passwords kept on the machine: unlinking cuts the access, it does not undo what was read or started before.

`npm run machine -- off` closes the machine's remote access altogether. A computer that has not connected for 30 days is unlinked by itself: link it again.

## When it does not work

| What you see | What to do |
|---|---|
| The machine is **Offline** | Is it on and awake? `tailscale status` on both sides, then the service's status on the machine. |
| `Atrium is not running on port 4848` | Start the service and read what it says. |
| `It no longer knows this computer` | It was unlinked there, or after 30 days. Remove it and link it again. |
| Sessions say Claude Code is not found, or not signed in | Sign in on the machine as the user that runs Atrium. The service's `PATH` must hold the folder of `claude` (`command -v claude`). |
| No folder to start a session in | The folders of `OFFICE_ROOTS` must exist. Create them and restart. |
