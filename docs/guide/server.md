# The server alone

[Français](server.fr.md) · [Guide index](README.md)

Atrium without the desktop app: one program, `atrium-server`, and you use it from a browser. This is how it runs on Linux, and on a Mac you only reach with SSH. There is no Node.js to install and nothing to build.

To follow its sessions from another computer, start with [Sessions on another computer](machines.md), which sends you here when it is time.

## What you need

- Linux (x64 or arm64, Debian 12, Ubuntu 22.04 or newer) or macOS (12 or newer).
- `git`, `curl` and `bash`. `perl` is used too, and Debian, Ubuntu and macOS have it already.
- An agent, installed and signed in: [Claude Code](https://code.claude.com/docs) or [another one](../../README.md#agents-and-models).

## Install

Paste this block. It takes the latest release for your system, puts it in `~/atrium` in a folder named after its version, and makes `~/atrium/current` point at it.

```bash
version=$(curl -fsSL -o /dev/null -w '%{url_effective}' https://github.com/Fantomiald/open-space/releases/latest | sed 's|.*/v||')
name=atrium-server-$version-$(uname -s | sed 's/Darwin/macos/;s/Linux/linux/')-$(uname -m | sed 's/x86_64/x64/;s/aarch64/arm64/')
mkdir -p ~/atrium && cd ~/atrium &&
curl -fL -o "$name.tar.gz" "https://github.com/Fantomiald/open-space/releases/download/v$version/$name.tar.gz" &&
tar -xzf "$name.tar.gz" && rm "$name.tar.gz" && ln -sfn "$name" current &&
./current/atrium-server --version
```

It ends with the version. You can also take the archive `atrium-server-<version>-<linux|macos>-<x64|arm64>.tar.gz` from the [releases page](https://github.com/Fantomiald/open-space/releases/latest) and unpack it yourself. Keep what is inside together: the program needs the files beside it.

The Mac archive is not signed. Downloaded with `curl`, it runs as it is. Downloaded with a browser, macOS blocks it: allow it once in **System Settings › Privacy & Security**, or run `xattr -dr com.apple.quarantine` on the folder.

## Run it

```bash
~/atrium/current/atrium-server
```

It prints a link that authorizes a browser of the same computer. Open it once (`--open` does it for you on a computer with a screen), then choose the folders sessions may work in, or set them beforehand with `OFFICE_ROOTS`. Ctrl+C stops it. The other settings are [environment variables](settings.md).

It listens on `127.0.0.1` only. From another computer or a phone, [link them](machines.md#link-the-two).

## Keep it running on Linux

A **service** is a program Linux starts by itself and restarts if it stops. This block writes one for Atrium, in your own account, and starts it. Run it connected as the user who will run Atrium (not through `su` or `sudo -u`), and paste it whole:

```bash
mkdir -p ~/projects ~/.config/systemd/user
cat > ~/.config/systemd/user/atrium.service <<EOF
[Unit]
Description=Atrium

[Service]
WorkingDirectory=$HOME
ExecStart=$HOME/atrium/current/atrium-server
Environment=PATH=$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin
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

`OFFICE_ROOTS` is the list of folders sessions may work in, separated by `:`. The folders must exist.

The service does not read your shell's settings (`.bashrc`). Its `PATH` must hold the folder of each program Atrium runs: your agent (`command -v claude`), and [Node.js](#what-still-needs-nodejs) if a script, MCP server or agent of your own calls it. A variable a session needs goes in the file as another `Environment=` line, and its name in `OFFICE_ENV_PASSTHROUGH`. After changing the file, run `systemctl --user daemon-reload`, then `systemctl --user restart atrium`.

| To | Run |
|---|---|
| See whether it runs | `systemctl --user status atrium` |
| Read what it says, with the link for a browser | `journalctl --user -u atrium -n 50` |
| Stop it | `systemctl --user stop atrium` |
| Start it again | `systemctl --user start atrium` |

## Keep it running on a Mac

`launchd` starts it when you log in and restarts it if it stops.

```bash
mkdir -p ~/projects ~/Library/LaunchAgents
cat > ~/Library/LaunchAgents/local.atrium.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>local.atrium</string>
  <key>ProgramArguments</key>
  <array><string>$HOME/atrium/current/atrium-server</string></array>
  <key>WorkingDirectory</key><string>$HOME</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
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

The user must be logged in on the Mac: turn on automatic login if it must come back alone after a restart, and keep it from sleeping. On macOS, Claude Code keeps its sign-in in the Keychain, which is locked in an SSH session: sign in from a Terminal on the Mac itself, or run `security unlock-keychain` first.

| To | Run |
|---|---|
| See whether it runs | `launchctl print gui/$(id -u)/local.atrium` |
| Read what it says | `tail -n 50 ~/Library/Logs/atrium.log` |
| Restart it | `launchctl kill SIGTERM gui/$(id -u)/local.atrium` |
| Stop it | `launchctl bootout gui/$(id -u)/local.atrium` |
| Start it again | `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.atrium.plist` |

## Update

Do it when no session is working: a restart stops the turn under way, with the terminals and whatever the sessions started. The conversations are kept: write to a session and it resumes.

Run the [Install](#install) block again, then restart:

```bash
systemctl --user restart atrium                      # Linux
launchctl kill SIGTERM gui/$(id -u)/local.atrium     # Mac
```

If the download fails, `current` is left as it was and Atrium goes on with the version it had. Run the block again.

## Go back to the version before

Each version stays in its own folder. Point `current` at the one you want, then restart as above:

```bash
ls ~/atrium
ln -sfn atrium-server-<version>-<system> ~/atrium/current
```

Your sessions, settings and keys are not in these folders but in `~/.open-space` (`OFFICE_DIR`), which every version reads. Delete the old folders when you no longer want them.

## Move an install made with npm

For a machine that runs Atrium from a clone, in `~/open-space`, with Node.js. Your sessions, settings, linked computers and phones are in `~/.open-space`, and the new server uses them where they are.

**Do not pull or delete `~/open-space`**: untouched, it is your way back. Do it when no session is working.

1. [Install](#install). Atrium is still running while you do.
2. Keep a copy of your service, then stop it:

```bash
# Linux
cp ~/.config/systemd/user/atrium.service ~/atrium/npm.service
systemctl --user stop atrium

# Mac
cp ~/Library/LaunchAgents/local.atrium.plist ~/atrium/npm.plist
launchctl bootout gui/$(id -u)/local.atrium
```

3. Write the new service with the block of [Linux](#keep-it-running-on-linux) or [a Mac](#keep-it-running-on-a-mac). If your old file had other lines (`Environment=`, other folders in `OFFICE_ROOTS`, a `PORT`, an `OFFICE_DIR`), put them in the new one. On Linux, `enable --now` does not restart a service already known: run `systemctl --user restart atrium` after the block.
4. Check that your sessions are there.

Node.js can stay: see [what still needs it](#what-still-needs-nodejs). If you keep Node.js from a version manager and your own scripts, MCP servers or agents call it, add its folder to the service's `PATH`.

To go back, put your copy back and restart:

```bash
# Linux
cp ~/atrium/npm.service ~/.config/systemd/user/atrium.service
systemctl --user daemon-reload && systemctl --user restart atrium

# Mac
launchctl bootout gui/$(id -u)/local.atrium
cp ~/atrium/npm.plist ~/Library/LaunchAgents/local.atrium.plist
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.atrium.plist
```

If you had already pulled, take the clone back to the version you had first: `git -C ~/open-space checkout v<version>`, then `cd ~/open-space && npm ci && npm run build`.

Without a service, stop `npm start` with Ctrl+C and run `~/atrium/current/atrium-server` instead, with the same variables.

## Build from source

You need Git, [Rust](https://rustup.rs) 1.91 or newer for the server, a C compiler and linker (`build-essential` on Debian and Ubuntu, `xcode-select --install` on a Mac), and [Node.js](https://nodejs.org/en/download) 22.18 or newer, which only builds the page: what you end up running does not use it.

```bash
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci --ignore-scripts
npm run build
```

Then build the same archive as a release, for this computer, and install it as the [Install](#install) block does. The archive is also left in `release/`:

```bash
file=$(node scripts/server.ts archive) &&
mkdir -p ~/atrium && tar -xzf "$file" -C ~/atrium &&
ln -sfn "$(basename "$file" .tar.gz)" ~/atrium/current
```

To only try the code, `npm start` builds and runs it ([README](../../README.md#run-from-source)).

## What still needs Node.js

The server does not. These do, and use the Node.js of the computer, with the Atrium app as with the server alone. Atrium ships none and downloads none.

| What | Why | Without Node.js |
|---|---|---|
| Codex | Its adapter is a script for Node.js 18 or newer. The `codex` command is needed too. | Codex stays in the list and says it needs Node.js. |
| The browser of a session | It runs through [Playwright's MCP server](https://github.com/microsoft/playwright-mcp), started with `npx`: your Node.js (18 or newer) must come with it. Chrome or Chromium is needed too. | The session has no browser for its agent, and its Browser tab says why. |
| The iOS simulator (Mac with Apple Silicon and Xcode) | [serve-sim](https://github.com/EvanBacon/serve-sim), which shows a device and touches it, is a package for Node.js 20 or newer. The app and the archive for these Macs hold it. | The device does not show, and Atrium says why. The rest works. |
| Dictation, the microphone of a message field | Its speech engine, [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), is a package for Node.js 18 or newer. The app and the archive hold it. The model is downloaded when you choose **Install**. | The model is not offered for download, what you dictate is not written, and the server's log says why. The rest works. |
| A script of yours (of a trigger or of a pipeline step) that calls `node` or `npm` | It is your command. | It fails, with the shell's message. |

The same goes for an MCP server or an agent of your own that is started with `node` or `npx`. Claude Code, installed with its own installer, needs none.

For what Atrium runs itself (Codex, the browser, the iOS simulator, dictation), Node.js is looked for in the `PATH` Atrium was started with (that of the service, if you use one; the Atrium app on a Mac takes the `PATH` of your login shell), in `/opt/homebrew/bin` and `/usr/local/bin`, then among the versions installed by nvm, fnm, Volta, asdf and mise. Installed it since? **Check again** looks again. Your own scripts, MCP servers and agents find `node` and `npx` in that `PATH` only. Node.js in Debian and Ubuntu's own packages can be too old for the browser; [NodeSource](https://github.com/nodesource/distributions) has recent ones.
