# The server in Rust

The server of `server/`, being rewritten so that an install carries no Node. It is not wired to anything yet: `npm start`
and the app still run `server/`. The program serves the built page, and the areas of `src/app/areas/` are plugged in one
by one: what a page asks of one not plugged in yet goes unanswered (`tests/contract.rs` names what is still missing).
What it says to its clients does not change (the messages of `shared/`, the HTTP addresses, the MCP tools, the command
line, the port, the data folder, the signs of a paired device).

```bash
cargo run --manifest-path server-rs/Cargo.toml -- --version
npm run build && cargo run --manifest-path server-rs/Cargo.toml   # prints its link; --open, --dev as server/index.ts
cargo test --manifest-path server-rs/Cargo.toml --test contract -- --ignored   # the contract tests on it, after a build
npm run check   # also cargo clippy, warnings refused
npm run lint    # also cargo fmt --check
npm test        # also cargo test
node scripts/tests-carried.ts server/once.test.ts   # which tests of the old server are still to be carried over
```

It needs Rust 1.91 or newer, with clippy and rustfmt (<https://rustup.rs>). Without Rust the three commands say so in one
line and check the rest; under CI they fail.

## Layout

`shared/` (crate `shared`) holds the types and the pure rules of `shared/`: no file, no network. `src/` (crate
`atrium-server`, library and program) holds one folder for each part of the server, each saying in its first line what
goes there. The folders and the libraries are all declared already: a new module adds its files inside its own folder,
and changes neither `Cargo.toml`, `lib.rs` nor a `mod.rs` above it.

`src/app/` puts the server together: `hub.rs` holds what every area shares and who is told what, and each file of
`areas/` is one part of the app. To plug one in, fill its file: the methods of the `Area` trait it needs, and the hooks
declared there, which the rest already calls. Then take its lines out of `NOT_PLUGGED_IN` in `tests/contract.rs`.

## Rules

**One thread.** The server runs on a `current_thread` runtime with a `LocalSet`; state is shared with `Rc` and `RefCell`,
tasks are started with `spawn_local`. What today's code does between two `await`s stays whole, as under Node.

```rust
let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
tokio::task::LocalSet::new().block_on(&runtime, async { /* everything */ });
```

- No `RefCell` borrow is held over an `await`: take what is needed, drop the borrow, then await. Clippy refuses it
  (`await_holding_refcell_ref`), but it does not see a borrow hidden in a struct of your own.
- What was read before an `await` may have changed after it: look again, as the TypeScript does.
- A slow read or computation goes to `tokio::task::spawn_blocking`; a short one stays where it is.

**What a module needs is given to it** as a trait, the way `deps` is given today, so that a test hands it a fake. A trait
kept as `dyn` with an async method returns `futures_util::future::LocalBoxFuture`.

**Time is tokio's** (`tokio::time`), paused and moved by hand in tests (`#[tokio::test(start_paused = true)]`). The date
and the time zone come from `jiff`, and the clock that gives "now" is one of the things a module is given.

**What JavaScript did without saying**, to be done on purpose:

- a length or a cut counts UTF-16 units, not bytes nor `char`s;
- a number that is whole is written without `.0`;
- a saved file is compared by value, not byte for byte, and keeps the fields this server does not know.

**Keys.** A key, a token or a secret has a type of its own, whose `Debug` prints nothing of it. None goes into a log or an
error message.

**Both systems.** What differs on Windows has its `#[cfg(windows)]` branch written with the rest, even where only the pull
request's checks can run it.

**TLS** is rustls with `ring` and Mozilla's root certificates (`webpki-roots`), as Node does today.

## Tests

Each test carried from a `.test.ts` file has that test's title as a line of its doc comment, word for word:

```rust
/// refuses a wrong host
#[test]
fn refuses_a_wrong_host() {}
```

One that cannot apply here is excused, with its reason:

```rust
// not carried: the exact title
// because: why it cannot apply
```

The TypeScript file is read whole before it is carried over: its comments hold the reasons.
