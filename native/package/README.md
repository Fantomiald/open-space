# The packages of the native app

`scripts/package-native.ts` makes the same files the Electron releases had (zip, dmg, NSIS installer, block maps, `latest-mac.yml`, `latest.yml`), so that an installed app updates itself to this one, and an AppImage and a deb for Linux.

| Command | What it makes, in `release/native/` |
| --- | --- |
| `npm run app:dev` | nothing packed: the app run from the sources, a debug build |
| `npm run app` | the app of this computer and its chip, signed ad hoc on macOS |
| `npm run app:win` | the Windows installer (x64; `app:win:arm64` for ARM64) |
| `npm run app:release` | signed and notarised: both chips on macOS, else this system |
| `npm run app:publish` | macOS (both chips) and Windows, then uploaded to a draft of the GitHub release |

After `--`, `--from-github` (not for `app:dev`) compiles nothing here: the programs of macOS and Windows x64 come from the `Release programs` workflow, for the commit checked out, which must be pushed. The command starts it and waits for it. `--windows-from-github` (`app:publish` alone) compiles macOS here while GitHub compiles Windows, which a push that changes `package.json` already started; if GitHub fails, Windows is compiled here too. This computer then packs, signs and notarises, so that no certificate leaves it.

After `--`: `--mac`, `--win`, `--linux`, `--x64`, `--arm64` (not for `app:publish`: its update files name every chip, nor for `app:dev`), and for `app` and `app:dev` `--headless-tools`, which keeps Rune's `--shot` and `--tree` in the program to look at the packaged app without a window.

`npm ci` first, and Rust with the target built for (`rustup target add x86_64-apple-darwin`). macOS is built on macOS, Linux on Linux (with the headers of [the window](../README.md#build-and-test)). Windows is built on Windows, or elsewhere with [cargo-xwin](https://github.com/rust-cross/cargo-xwin), which downloads Microsoft's libraries under Microsoft's licence.

## Signing

| | Variables |
| --- | --- |
| macOS certificate | the "Developer ID Application" one of the keychain; `CSC_NAME` when there are several. `CSC_LINK` is not read |
| macOS notarisation | `APPLE_API_KEY`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` (or `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID`; or `APPLE_KEYCHAIN_PROFILE`) |
| Windows | none today: the installer is not signed. `WIN_CSC_LINK` and `WIN_CSC_KEY_PASSWORD` sign it (`signtool`, or `osslsigncode` outside Windows) |
| publication | `GH_TOKEN`, and `gh` |

A variable that is missing is named before anything is built. A publication that stops half way is run again: it completes the draft, the `latest*.yml` going up last. A release already published is never written over.

Linux is not in `app:publish`: once the release is published, its tag starts [`package.yml`](../../.github/workflows/package.yml), whose `attach` job adds the AppImage, the deb, then `latest-linux.yml` to it, as `server-release.yml` does for the archives of the server. It takes some 45 minutes, during which an installed AppImage finds nothing new. Only x64 is built there.

## What is inside

Beside the program (`Contents/Resources` on macOS, `resources` elsewhere): the server (`snowkite-server`, built from `server/` for the package's system and chip) with what it looks for beside itself, laid as in the archive of the server alone ([`layBeside`](../../scripts/server.ts)): the page for phones (`dist/`), the adapter of Codex, the program that hears what is dictated (`snowkite-dictation`, built from [`server/dictation`](../../server/dictation)) with the two libraries it loads (`onnxruntime` and `sherpa-onnx-c-api`), on a Mac with Apple Silicon the simulators' host with `serve-sim` and `ws`, and the licences. Everything native is a plain file, none is in an archive, and on macOS each is signed; before the app opens a saved key for the server, it checks that what runs is the signed one. The dictation's model is never in a package: the user installs it from the app. The app needs macOS 13.5: `latest-mac.yml` says so, and an older Mac keeps the app it has.

Those two libraries are the shared build of [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), fetched and checked by fingerprint ([`speech-engines.mjs`](../../scripts/speech-engines.mjs)). The static build would make a single file, but hears some three and a half times slower. Signed ad hoc on macOS, `snowkite-dictation` goes without the hardened runtime, which would refuse them.

No Node is shipped, and dictation needs none. The server runs the host of the simulators and the adapter of Codex with the computer's own, and says so where there is none ([what still needs it](../../docs/guide/server.md#what-still-needs-nodejs)).

## Sizes

Measured in [native-measures.md](../../docs/native-measures.md).

## The packager

electron-builder is kept for one thing: `--prepackaged` packs the folder the script laid out. It makes the files, names and block maps the installed apps already update from. It packs and downloads no Electron, but reads a version of it before it starts, so `electron-builder.yml` states one. The icons, the entitlements and `installer.nsh` are in this folder.
