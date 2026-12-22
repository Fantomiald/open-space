# The prototypes of a native window

What was built to choose between Rune and GPUI for a native interface. The result is in [docs/RUST-UI-CHOICE.md](../docs/RUST-UI-CHOICE.md). Nothing of Atrium itself changes, and the app does not ship any of this.

| Folder | |
| --- | --- |
| [core](core) | connection and state, shared by both windows, without any interface library |
| [rune](rune/README.md) | the window in Rune |
| [gpui](gpui/README.md) | the window in GPUI, and the bench for the three screens |
| [web](web/README.md) | the Rune window built for a phone's browser |
| [server](server) | today's server run by Bun, and its measures |
| [docs/measures](docs/measures) | the figures of the three screens |
| [notes](notes) | what each piece took, and what is missing |

## Run each without a window on the screen

Every command is given from the root of the repository, after `npm ci && npm run build`. Tried on macOS only. Do not start a window program any other way if nothing may open: `cargo run` on either window shows it.

### The server they need

A throwaway Atrium with made up data, never the one you work in (port 4848 is refused). It prints a pair link, and Ctrl+C removes everything.

```sh
node prototype/gpui/bench/serve.ts          # or `serve.ts 200` for fewer sessions
```

In another terminal, put that link in the environment:

```sh
export ATRIUM_PAIR='<the pair link>'
```

### The Rune window

A picture (without the mod's web view) and the accessibility tree, in a sandbox that cannot reach the screen:

```sh
prototype/rune/headless.sh --shot window.png --tree tree.json
```

Never start a release build made without the feature `rune/tooling`: it ignores Rune's headless options and opens a real window.

### A mod in the Rune window

The real page needs a window, so this one has a window that is never shown. It writes what it saw and `mod.png` into the folder given, then asks for the mod to be removed: move `mods/demo` out of the server's `office` folder within 20 seconds, or it ends with an error there.

```sh
ATRIUM_MOD_PROOF=/tmp/mod cargo run --manifest-path prototype/rune/Cargo.toml --example mod_hidden
```

### The GPUI window

The window stays hidden and is written to a picture, without the mod's web view:

```sh
cargo run --manifest-path prototype/gpui/Cargo.toml --release --features shot -- --shot window.png
```

### The page in a phone's browser

Needs Docker to build, and Google Chrome, which runs headless. `measure.ts` starts the server it needs itself.

```sh
prototype/web/build.sh
node prototype/web/measure.ts
```

### The measures

The bench starts its own servers and shows no window, unless `--display` is added:

```sh
node prototype/gpui/bench/compare.ts --minutes 1 --runs 3 --json results.json
node prototype/docs/measures/table.ts       # the tables of notes/measures.md from the kept files
```

The server, on Node and on Bun:

```sh
(cd prototype/server/bun && npm ci && npm run build)
node prototype/server/measure.ts --server node --server bun
```

## Tests

None opens a window.

```sh
for crate in core rune gpui; do cargo test --manifest-path prototype/$crate/Cargo.toml || break; done
```
