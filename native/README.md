# The native window

Atrium's interface for a computer, drawn with [Rune](https://github.com/anomalyco/rune): why, and the plan of the move, in [docs/RUST-UI-CHOICE.md](../docs/RUST-UI-CHOICE.md). The app does not ship it yet.

| | |
| --- | --- |
| `core` | the connection to the server, what it said, and the logic of each place, without any interface library |
| `app` | the window |
| `tools/serve.ts` | a throwaway server with made up data, two pipelines, a demo mod and changed files in its first conversation |

It has the list of sessions, one conversation in Markdown with selection and search (Cmd+F), the message box and one mod with a menu above it. The pipeline graph is shown alone, with `--part graph`. A line at the top says when the server is not there. Tried on macOS only.

## Build and test

A recent stable Rust (tried with 1.100). Rune is pre-release and pinned to one git revision in `app/Cargo.toml`.

```sh
cd native && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
```

## Run

It runs against a throwaway Atrium, never against the one you work in (port 4848 is refused). From the root of the repository:

```sh
npm ci && npm run build
node native/tools/serve.ts        # prints a pair link; Ctrl+C removes everything (--every-change: every kind of file)
```

In another terminal, to get a picture and the accessibility tree without any window (macOS):

```sh
ATRIUM_PAIR='<the pair link>' native/headless.sh --shot window.png --tree tree.json
```

| Option | |
| --- | --- |
| `--shot <file.png>` | a picture of the window, without the mod's web view |
| `--tree <file.json>` | its elements and accessibility tree |
| `--after <seconds>` | how long the server has to speak first (3) |
| `--part <name>` | one piece alone: `graph` (the pipelines, [what was tried](../docs/native/graph.md)), `terminal` (a shell of the first session, [notes](../docs/native/terminal.md)), `picture` (a session's browser, [how it works](../docs/native/picture.md)) or `diff` ([written](../docs/native/diff.md)) |

`headless.sh` builds a release with Rune's headless tools and runs it in a sandbox that cannot reach the window server. Use it rather than `cargo run`, which opens a window: a release build without those tools ignores Rune's headless flags, which is why the program refuses `--shot` and `--tree` there.
