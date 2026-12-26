# The packages of the native app

`scripts/package-native.ts` makes the same files the Electron releases had (zip, dmg, NSIS installer, block maps, `latest-mac.yml`, `latest.yml`), so that an installed app updates itself to this one, and an AppImage and a deb for Linux.

| Command | What it makes, in `release/native/` |
| --- | --- |
| `npm run app:dev` | nothing packed: the app run from the sources, a debug build |
| `npm run app` | the app of this computer and its chip, signed ad hoc on macOS |
| `npm run app:win` | the Windows installer (x64; `app:win:arm64` for ARM64) |
| `npm run app:release` | signed and notarised: both chips on macOS, else this system |
| `npm run app:publish` | macOS (both chips) and Windows, then uploaded to a draft of the GitHub release |

After `--`: `--mac`, `--win`, `--linux`, `--x64`, `--arm64` (not for `app:publish`: its update files name every chip, nor for `app:dev`), and for `app` and `app:dev` `--headless-tools`, which keeps Rune's `--shot` and `--tree` in the program to look at the packaged app without a window.

`npm ci` first, and Rust with the target built for (`rustup target add x86_64-apple-darwin`). macOS is built on macOS, Linux on Linux (with the headers of [the window](../README.md#build-and-test)). Windows is built on Windows, or elsewhere with [cargo-xwin](https://github.com/rust-cross/cargo-xwin), which downloads Microsoft's libraries under Microsoft's licence.

The build downloads Node from nodejs.org and uses it only when its sum is the one written in the script: a new Node version is its number and six sums there.

## Signing

| | Variables |
| --- | --- |
| macOS certificate | the "Developer ID Application" one of the keychain; `CSC_NAME` when there are several. `CSC_LINK` is not read |
| macOS notarisation | `APPLE_API_KEY`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` (or `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID`; or `APPLE_KEYCHAIN_PROFILE`) |
| Windows | none today: the installer is not signed. `WIN_CSC_LINK` and `WIN_CSC_KEY_PASSWORD` sign it (`signtool`, or `osslsigncode` outside Windows) |
| publication | `GH_TOKEN`, and `gh` |

A variable that is missing is named before anything is built. A publication that stops half way is run again: it completes the draft, the `latest*.yml` going up last. A release already published is never written over.

## What is inside

Beside the program (`Contents/Resources` on macOS, `resources` elsewhere): Node, `port.mjs`, `app/` (the server's bundle, the page for phones, codex-acp, node-pty, the dictation's engine: `sherpa-onnx-node` and the one of the package's system and chip; on macOS `serve-sim` and `ws` for the iOS simulators) and `licenses/`. Everything native is a plain file, none is in an archive, and on macOS each is signed. The dictation's model is never in a package: the user installs it from the app. Node needs macOS 13.5: `latest-mac.yml` says so, and an older Mac keeps the app it has.

`port.mjs` also runs the process of the iOS simulators for the server, with the same Node, when the server asks: `app/server/simulator-host.js`, one for the sharp picture and one for the light one, stopped with the server. It gets no key of the environment, and what it prints goes to `server.log`.

The process of the dictation, `app/server/dictation-host.js`, is run the same way, one at a time, with the model the server names. It gets no key either, only what it prints on stderr goes to `server.log`, and its address is written nowhere.

## Sizes

Version 2.7.1, 24 December 2026. Most of it is Node (about 115 MB unpacked).

| Package | Size |
| --- | --- |
| macOS, Apple Silicon: zip, dmg | about 74 MB, 75 MB (200 MB once installed) |
| macOS, Intel: zip, dmg | about 78 MB, 78 MB |
| Windows x64: installer | 50 MB |
| Linux arm64: AppImage, deb | 78 MB, 61 MB (about 210 MB once installed) |

The table is from before the simulators and the dictation engine. Version 2.14.3, 25 December 2026, they add about 12 MB to the macOS Apple Silicon zip (40 MB once installed, 36 MB of it the engine) about 9 MB to the Windows installer (24 MB once installed, the engine alone), and about 14 MB to the Linux arm64 packages (41 MB once installed).

The Electron releases were about 134 to 142 MB on macOS and 129 MB on Windows. Linux x64 is built by CI.

## The packager

electron-builder is kept for one thing: `--prepackaged` packs the folder the script laid out. It makes the files, names and block maps the installed apps already update from. It packs and downloads no Electron, but reads a version of it before it starts, so `electron-builder.yml` states one. The icons, the entitlements and `installer.nsh` are in this folder.
