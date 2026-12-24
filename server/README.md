# The server

Atrium's server, in Rust. The desktop app runs it (`desktop/server.ts`), and so do `npm start` and `npm run dev`.
`contract/` tries it from outside: what it says to its clients (the messages of `shared/`, the HTTP addresses, the MCP
tools, the command line, the port, the data folder, the signs of a paired device).

```bash
npm start               # builds the page and the program (release), runs it, opens it
npm run dev             # the program built and started again when its sources change, and Vite
npm run machine -- status                                  # the program's `machine` command
cargo run --manifest-path server/Cargo.toml -- --version   # the program alone
npm run check   # also cargo clippy, warnings refused
npm run lint    # also cargo fmt --check
npm test        # also cargo test and contract/
```

It needs Rust 1.91 or newer, with clippy and rustfmt (<https://rustup.rs>). Without Rust `check`, `lint` and `test` say
so in one line and go on with the rest; under CI they fail.

## Layout

`shared/` (crate `shared`) holds the types and the pure rules of the repository's `shared/`: no file, no network. `src/` (crate
`atrium-server`, library and program) holds one folder for each part of the server, each saying in its first line what
goes there. The folders and the libraries are all declared already: a new module adds its files inside its own folder,
and changes neither `Cargo.toml`, `lib.rs` nor a `mod.rs` above it.

`src/app/` puts the server together: `hub.rs` holds what every area shares and who is told what, and each file of
`areas/` is one part of the app: the methods of the `Area` trait it needs, and the hooks declared there, which the rest
calls.

## Rules

**One thread.** The server runs on a `current_thread` runtime with a `LocalSet`; state is shared with `Rc` and `RefCell`,
tasks are started with `spawn_local`. What runs between two `await`s stays whole.

```rust
let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
tokio::task::LocalSet::new().block_on(&runtime, async { /* everything */ });
```

- No `RefCell` borrow is held over an `await`: take what is needed, drop the borrow, then await. Clippy refuses it
  (`await_holding_refcell_ref`), but it does not see a borrow hidden in a struct of your own.
- What was read before an `await` may have changed after it: look again.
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

A test carried from the TypeScript server, which this one replaced, keeps that test's title as a line of its doc comment,
word for word:

```rust
/// refuses a wrong host
#[test]
fn refuses_a_wrong_host() {}
```

`node scripts/tests-carried.ts <file.test.ts>` says which titles of a test file have no such line: for a test of the old
server that arrives from a branch started before it went. One that cannot apply here is excused, with its reason:

```rust
// not carried: the exact title
// because: why it cannot apply
```

`fixtures/` holds real outputs of `claude -p` and of the agents (cleaned), the stand-ins the tests run, and
`device-rules.json`: what each kind of device may send and is sent. A change of those rules made on purpose is written
there with `ATRIUM_RECORD=1 cargo test device_rules`, and read in the diff.
