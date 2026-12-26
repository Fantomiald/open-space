# The shared core and the Rune skeleton

Measured on macOS (Apple silicon), Rust 1.100.1, Rune at `42a2073936bd98a4bc24c3029bb7245ebdb3808e`, GPUI Kit 1.1.0. "Tried" means run here; "read" means taken from the documentation or the source.

## What moved

`native/core` holds the connection, the state, the order and words of the session list, the drafts and what the message box sends, and the script that stands in for the page around a mod. Its tests run without any interface library. The GPUI window, tried then and not in this tree, used it and drew the same picture as before, pixel for pixel, against the same server (tried).

## The two toolkits, for this piece

| | Rune | GPUI |
| --- | --- | --- |
| Work | a new crate: the same start, a window with four empty places | the existing window, moved onto the core, plus `--part` |
| Time from first line to working | about 6 minutes, 2 of them the first release build; about 5 minutes of reading Rune's source came before | about 6 minutes, together with writing the core |
| Failed builds, not counting tests written first | 1 (a colour is not made from a number with `hex`, padding is not `p`) | 1 (GPUI's event trait cannot be given to a type of another crate for events of another crate) |
| Corrections after it built | 2, both layout: the message box was drawn over the conversation, then the conversation did not fill its column | 0 |
| Lines | 581, 114 of them tests | 261 added and 1,653 removed from its sources |

The time says little about either toolkit: one window was new and empty, the other existed.

## What Rune gave (tried)

- A picture and the accessibility tree from command line flags, with no window server at all.
- Tests on a headless runtime: find an element, read where it is drawn, read the accessibility tree.
- A waker and a per-frame `poll`, enough to bring the server's messages in from a thread.
- Frame times printed by every headless run.
- Both crates built for `wasm32-unknown-unknown` at that time (in the `rust:1.99-bookworm` container, not opened in a browser); this is not checked since.

## What had to be built

- `--shot` and `--tree` on top of Rune's `--snap` and `--tree`, paced to the real clock (`--realtime`) so that the server has time to speak.
- A refusal of those two options in a release build without Rune's `tooling` feature, which would open a real window instead (read).
- The sandbox script.
- In both: `--part`, and a way to hand a piece the messages the state does not read.

## What is missing or not tried

- The window has been opened on a screen since: it is the app, tried on macOS.
- Linux and Windows are built, tested and packaged in CI.
- The Rune test build warns that its unwind table is too large for the linker to encode (tried). The tests pass.
- The pipeline graph, the diff, Markdown with diagrams and web views for mods are all used now.
- `cargo` 1.99 warns that it does not know the `lints.cargo` key of the two new manifests; 1.100 needs it, or it lists the dependencies declared ahead of their use.
