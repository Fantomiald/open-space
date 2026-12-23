# The same window in Rune (prototype)

The window of [prototype/gpui](../gpui), drawn with [Rune](https://github.com/anomalyco/rune) instead, so that the two can be compared. What is not drawing is in [prototype/core](../core) and shared by both. Nothing of Atrium itself changes, and the app does not ship it.

It has the list of sessions, one conversation in Markdown with selection and search (Cmd+F), the message box and one mod with a menu above it. A line at the top says when the server is not there. Tried on macOS only.

## Build and test

A recent stable Rust (tried with 1.100). Rune is pre-release and pinned to one git revision in `Cargo.toml`.

```sh
cd prototype/core && cargo test && cargo clippy --all-targets -- -D warnings
cd ../rune && cargo test && cargo clippy --all-targets -- -D warnings
```

## Run

It runs against the throwaway Atrium of the other prototype, never against the one you work in (port 4848 is refused). From the root of the repository:

```sh
npm ci && npm run build
node prototype/gpui/bench/serve.ts        # prints a pair link; Ctrl+C removes everything
```

In another terminal, to get a picture and the accessibility tree without any window:

```sh
ATRIUM_PAIR='<the pair link>' prototype/rune/headless.sh --shot window.png --tree tree.json
```

| Option | |
| --- | --- |
| `--shot <file.png>` | a picture of the window |
| `--tree <file.json>` | its elements and accessibility tree |
| `--after <seconds>` | how long the server has to speak first (3) |
| `--part <name>` | one piece alone: `graph`, `terminal`, `picture` or `diff` (all empty for now) |

`headless.sh` builds a release with Rune's headless tools and runs it in a sandbox that cannot reach the window server. Use it rather than `cargo run`: a release build without those tools ignores Rune's headless flags, which is why the program refuses `--shot` and `--tree` there.

## Web

The same program runs in a browser, one screen at a time on a phone: [prototype/web](../web) says how to build, serve and measure it.
