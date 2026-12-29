# The native app tried on Linux and Windows

## Linux, from a clean container

```sh
native/package/ci/linux.sh    # needs Docker only
```

It checks, lints, tests, builds and packages this folder in one container. A second container with nothing that builds installs the deb with what it declares, draws the window on a virtual screen, has a session answered by the stand-in agent, quits and starts again, starts the AppImage, then removes the package. Logs and pictures: `release/native-ci/linux/`. A failure names its step.

## Windows, in the pull request's run

The `native` job of `.github/workflows/ci.yml` runs the Rust tests and keeps a picture of the window drawn without a screen (`windows-picture`). The `package` job of `.github/workflows/package.yml` installs the last published Snowkite on made up data, runs the new installer silently over it, starts and stops the new app and compares the folders (`windows-over-published`, kept by a red run too, with a picture of the screen when a step failed). The steps are in [windows.ts](windows.ts). They install Snowkite and write in `%APPDATA%`, so they refuse to run anywhere but on a GitHub runner.

`package.yml` (Linux and Windows) and `package-mac.yml` run on `main`, on release tags (`v*`), and on a pull request that touches what packaging reads (their `paths`). For the installers of any other branch, start them by hand (`Run workflow`, or `gh workflow run package.yml --ref <branch>`, once the file is on `main`). Those made for a pull request are built without link-time optimisation, to come sooner; the others keep the release setting.

From another computer, the Windows program is compiled and linted with [cargo-xwin](https://github.com/rust-cross/cargo-xwin): `cargo xwin clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` in `native/`.

## What nobody has run on a real Windows

The program is compiled for Windows and its checks are written, but no person has used it there:

- the window itself: drawing, resizing, several screens of different scales, its place kept
- the keyboard (shortcuts, accents, an input method), the trackpad and a screen reader
- the tray icon, closing to it and quitting from it, a second start
- notifications and the count on the taskbar
- the installer and its update, from the installed Snowkite and then from the native one (it is not signed)
- the keys saved by the installed app, opened by the new one
- mods, sent pages and PDF files (WebView2), claude.ai pages and signing in there
- the terminal, links and files opened by the system, spelling and dictation

The same holds on a real Linux desktop, apart from what the container above does. There the app has no updates, and on a desktop without a tray (GNOME without an extension) a closed window leaves the app running with no menu to quit it.
