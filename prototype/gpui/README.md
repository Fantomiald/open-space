# A native window for Atrium (prototype)

A small window written in Rust with [GPUI](https://www.gpui.rs) and [GPUI Kit](https://github.com/longbridge/gpui-kit), on the same server as the browser page: the sessions, one conversation, the message box and one mod. It exists to compare a native screen with the React one. Nothing of Atrium itself changes, and the app does not ship it.

So far the window connects, lists the sessions, shows the end of the conversation as plain text and follows it live. The message box does not send yet, and the mod is only named. Tried on macOS only.

## Build

A recent stable Rust (tried with 1.100). Xcode is not needed: the shaders are compiled when the program starts.

```sh
cd prototype/gpui
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
```

## Run

It runs against a throwaway Atrium with made up data, never against the one you work in (port 4848 is refused). From the root of the repository:

```sh
npm ci && npm run build
node prototype/gpui/bench/serve.ts        # 2300 sessions and a demo mod; Ctrl+C removes everything
```

It prints a pair link. In another terminal:

```sh
cd prototype/gpui
ATRIUM_PAIR='<the pair link>' cargo run --release
```

The link is read from the environment only, and only a server of this computer is accepted (`127.0.0.1` or `localhost`). When the server stops, a line at the top says so, and the window connects again once it is back. Cmd+Q quits.

## A picture of the window

For when the screen cannot be looked at (locked, or a remote shell): the window stays hidden and is written to a PNG after a few seconds (3 by default), then the program quits. The mod's web view is not in it.

```sh
ATRIUM_PAIR='<the pair link>' cargo run --release --features shot -- --shot window.png --after 3
```
