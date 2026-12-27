# Sessions on another computer

[Français](machines.fr.md) · [Guide index](README.md)

Run sessions on a second computer (a VPS, a Mac mini, the office PC) and follow them from your own Snowkite. They go on when your computer sleeps or is switched off.

Two words are used here:

- **your computer**: where you look at Snowkite.
- **the machine**: the other computer. It runs its own Snowkite, with no screen needed.

The two talk over [Tailscale](https://tailscale.com), a private network between your devices: no port to open on your router or firewall. Keys and accounts stay on each computer, nothing is copied.

> Linking gives your computer a terminal on the machine and its files, as much as an SSH session: Snowkite does not show it the machine's keys and accounts, but that terminal can go and read them. Link only your own computers. The machine gets nothing of your computer: no access, no key, no session.

## What you need

- A machine with Linux or macOS. The Linux commands below are for Debian and Ubuntu.
- Snowkite on your computer.
- Tailscale on both, signed in to the same Tailscale account.
- An account for the agent the machine will run: [Claude Code](https://code.claude.com/docs) here.

Pick your case: [Linux](#a-linux-machine), [a Mac with the app](#a-mac-with-the-app) or [a Mac without the app](#a-mac-without-the-app). Then [link the two](#link-the-two).

## A Linux machine

Connect to it with SSH, **directly as the user who will run Snowkite**: not as `root`, and not through `su` or `sudo -u`, or the `systemctl --user` commands below will not find your session.

### Only have `root`?

A new server often comes with `root` alone. Connected as `root`, create the user:

```bash
apt-get update && apt-get install -y sudo
adduser snowkite
usermod -aG sudo snowkite
install -d -m 700 -o snowkite -g snowkite /home/snowkite/.ssh
install -m 600 -o snowkite -g snowkite /root/.ssh/authorized_keys /home/snowkite/.ssh/authorized_keys
```

`adduser` asks for a password, which `sudo` will ask you for: press Enter at its other questions, then `y`. The last two lines let you in with the SSH key you use for `root`: skip them if you connect with a password. Then type `exit` and connect again as `ssh snowkite@<address of the server>`. If the connection drops on the way, `passwd snowkite` sets the password again.

### 1. Git

```bash
sudo apt-get update
sudo apt-get install -y git curl
```

On another distribution, install the same with its package manager. Snowkite needs no Node.js here: see [what still needs it](server.md#what-still-needs-nodejs) if you want Codex or a browser in the sessions.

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

`tailscale up` prints an address to sign in with. The last command lets your user publish Snowkite's address without `sudo`.

Then, in the Tailscale admin console:

1. In [DNS](https://login.tailscale.com/admin/dns), turn on MagicDNS, then **HTTPS Certificates**. The names of your machines then appear in public certificate logs.
2. In [Machines](https://login.tailscale.com/admin/machines), open the menu of the machine and choose **Disable key expiry**, or it will drop off your network after some months.

### 5. Snowkite

Do [Install](server.md#install), as the same user.

### 6. Keep it running

Do [Keep it running on Linux](server.md#keep-it-running-on-linux). The sessions work in `~/projects`: there is no screen to choose other folders on, so change `OFFICE_ROOTS` in the service to do that.

Now [link the two](#link-the-two).

## A Mac with the app

1. Install Snowkite on that Mac, install Claude Code and sign in, install Tailscale and sign in.
2. In **Settings › Folders and notes**, choose the folders sessions may work in.
3. In **Settings › Devices**, turn Tailscale on (**Remote access**). Do what it asks until it says **Ready**.
4. Add Snowkite to **System Settings › General › Login Items**, so it opens after a restart. To come back after a power cut with nobody there, the Mac must also log in by itself.
5. Keep the Mac awake: in **System Settings › Energy** (or **Battery**, under **Options**), stop it from sleeping when the display is off.

Closing the Snowkite window keeps the sessions running. Quitting the app stops them, and the machine is offline until you open it again.

To link it, use **Settings › Devices › Link a device › Give access to this computer** there instead of the commands below: it shows an address to paste on your computer, then the same 6 digits to compare, and you choose **Yes, allow**.

## A Mac without the app

For a Mac you only reach with SSH. You need Git (`xcode-select --install`), Claude Code signed in, and Tailscale signed in with HTTPS certificates on (see [step 4](#4-tailscale) for the admin console; on a Mac, `--operator` is not needed).

Do [Install](server.md#install), then [Keep it running on a Mac](server.md#keep-it-running-on-a-mac). Then [link the two](#link-the-two).

## Link the two

On a machine with no screen, `snowkite-server machine` does what **Settings › Devices** does. Snowkite must be running there. In an SSH session on the machine:

```bash
~/snowkite/current/snowkite-server machine on
```

It answers in the language of your SSH session (its `LANG`): French if it is French, English otherwise. It says `Remote access is ready: https://<machine>.<your-network>.ts.net`. If something is missing, it says what and how to fix it: do that, and run it again. Then:

```bash
~/snowkite/current/snowkite-server machine link
```

It prints an address, good for 2 minutes and only once.

In a clone of the sources, `npm run machine -- on` does the same as `snowkite-server machine on`. A `PORT` or an `OFFICE_DIR` set in the service must be given to the command too.

1. On your computer, open **Settings › Devices › Link a device › Drive another computer**, paste the address and choose **Continue**.
2. Both sides show 6 digits. Check that they are the same.
3. In the SSH session, answer `y`.

The machine shows **Online** in Settings. You can rename it there. One machine can be linked for now.

Keep the address to yourself while it is good: whoever uses it first asks to be linked, and only your `y` lets them in.

## Using it

In a new session, a choice beside the folder offers **This computer** or the machine. On the machine, the folders, recent folders, conversations, branches, models, modes and agents offered are the machine's.

The machine has its own [limit of live sessions](sessions.md#the-limit-on-active-sessions), 12 by default, and those you start from your computer count in it. It is set on the machine: **Settings > Sessions > Live sessions** where it has the app, else `OFFICE_MAX_LIVE` ([Environment variables](settings.md)).

Its sessions are in your list with a badge. The thread, terminal, Git panel (commit, push and pull requests, with the machine's GitHub), files, branches and agents' browser work as usual, on the machine: files you attach are sent there. The browser needs Chrome or Chromium on the machine (on Debian, `sudo apt-get install -y chromium`; on Ubuntu, take [Google Chrome](https://www.google.com/chrome/), its own `chromium` is a snap).

**When the connection drops**, the sessions go on over there. Snowkite says the machine is offline, and what you type stays in the field. When it is back, the thread catches up, with nothing missing nor doubled. If the machine restarted meanwhile, or the cut lasted more than five minutes, and a message had not reached it for sure, Snowkite says so and puts the text back in the field instead of sending it late or twice.

**When your computer is off**, the sessions go on too. A permission or a question waits for you there. Notifications come from your computer, so you get them only while it is on and awake.

## On your phone

A phone linked to **your computer** (not to the machine) sees the sessions of the machine in the same list, with their badge. It can do on them what it can do on your computer's sessions, set in **Settings › Devices › Phone permissions**, and never more than your computer can do on the machine. Adding a machine, or linking another computer to yours, is done on the computer only, even for a phone with full access.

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

On a machine without the app, follow [Update](server.md#update). The Mac app updates itself. A machine that still runs from a clone, with npm, is [moved](server.md#move-an-install-made-with-npm) once: `git pull` alone is not enough.

## Unlinking

Either side can do it, and it takes effect at once.

- **From your computer**: **Settings › Devices**, the machine’s “⋯” menu, **Remove**. Its sessions leave your list and go on over there. If the machine is offline, it cannot be told: unlink your computer on the machine too.
- **From the machine**: `~/snowkite/current/snowkite-server machine list` shows the linked computers, `machine revoke <name>` unlinks one. With a screen, **Settings › Devices**. Do this if you lose your computer, then change the keys and passwords kept on the machine: unlinking cuts the access, it does not undo what was read or started before.

`~/snowkite/current/snowkite-server machine off` closes the machine's remote access altogether. A computer that has not connected for 30 days is unlinked by itself: link it again.

## When it does not work

| What you see | What to do |
|---|---|
| The machine is **Offline** | Is it on and awake? `tailscale status` on both sides, then the service's status on the machine. |
| `Snowkite is not running on port 4848` | Start the service and read what it says. |
| `It no longer knows this computer` | It was unlinked there, or after 30 days. Remove it and link it again. |
| Sessions say Claude Code is not found, or not signed in | Sign in on the machine as the user that runs Snowkite. The service's `PATH` must hold the folder of `claude` (`command -v claude`). |
| No folder to start a session in | The folders of `OFFICE_ROOTS` must exist. Create them and restart. |
