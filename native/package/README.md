# The packages of the native app

`scripts/package-native.ts` makes the same files the Electron app publishes (zip, dmg, NSIS installer, block maps, `latest-mac.yml`, `latest.yml`), and an AppImage and a deb for Linux. The Electron app and its `app` scripts stay until the switch.

| Command | What it makes, in `release/native/` |
| --- | --- |
| `npm run native:app` | the app of this computer and its chip, signed ad hoc on macOS |
| `npm run native:win` | the Windows installer (x64) |
| `npm run native:release` | signed and notarised: both chips on macOS, else this system |
| `npm run native:publish` | macOS (both chips) and Windows, then uploaded to a draft of the GitHub release |

After `--`: `--mac`, `--win`, `--linux`, `--x64`, `--arm64` (not for `native:publish`: its update files name every chip), and for `native:app` `--headless-tools`, which keeps Rune's `--shot` and `--tree` in the program to look at the packaged app without a window.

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

Beside the program (`Contents/Resources` on macOS, `resources` elsewhere): Node, `port.mjs`, `app/` (the server's bundle, the page for phones, codex-acp, node-pty) and `licenses/`. Node needs macOS 13.5: `latest-mac.yml` says so, and an older Mac keeps the app it has.

## Sizes

Version 2.7.1, 24 December 2026. Most of it is Node (about 115 MB unpacked).

| Package | Size |
| --- | --- |
| macOS, Apple Silicon: zip, dmg | about 74 MB, 75 MB (200 MB once installed) |
| macOS, Intel: zip, dmg | about 78 MB, 78 MB |
| Windows x64: installer | 50 MB |
| Linux arm64: AppImage, deb | 78 MB, 61 MB (about 210 MB once installed) |

The Electron app's are about 134 to 142 MB on macOS and 129 MB on Windows. Linux x64 is built by CI.
