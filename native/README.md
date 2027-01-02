# The native window

Snowkite's interface for a computer, drawn with [Rune](https://github.com/anomalyco/rune): why, and the plan of the move, in [docs/RUST-UI-CHOICE.md](../docs/RUST-UI-CHOICE.md). It is the app: `npm run app:dev` runs it from the sources, `npm run app` packs it.

| | |
| --- | --- |
| `core` | the connection to the server, what it said, and the logic of each place, without any interface library: `net`, `protocol`, `state/<piece>`, `help`, `rules`, `words` |
| `app` | the window: `screens/<screen>`, `desktop/<subject>` (the side of the system), `theme`, `kit`, `icons`, `sound`, `keys`, `access` |
| `tools/serve.ts` | a throwaway server with made up data, two pipelines, a demo mod and changed files in its first conversation |
| `tools/pictures.ts` | pictures of the page and of the window side by side |
| `tools/convert-words.ts` | writes `core/src/words` from `src/i18n`, the only source of the words: run it after a change there, the tests fail until then |

It has every screen of the page: [parity.md](../docs/native/parity.md) lists them one by one, with what differs and why. A line at the top says when the server is not there. Tried on macOS; the mod also on Linux in a container, and built but never run on Windows ([mods](../docs/native/mods.md)).

How it is packaged, signed and published: [package/README.md](package/README.md).

## Build and test

Rust 1.99 or newer (tried with 1.100): an older cargo cannot read the manifest of Rune and only says it finds no package named `rune`. Rune is pre-release and pinned to one git revision in `app/Cargo.toml`.

From the root of the repository, `npm run check`, `npm run lint` and `npm test` run `cargo clippy`, `cargo fmt --check` and `cargo test` here with the rest. Without Rust they say so in one line and go on (they fail under CI); `SNOWKITE_NATIVE=skip` leaves this folder out. By hand:

```sh
cd native && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
```

Run by hand, `cargo test` is started in `native/`: `.cargo/config.toml` gives the threads of the tests the 8 MiB of stack the window has, and cargo reads it from there only.

On Linux the build needs the headers of GTK 3 and WebKitGTK 4.1 (`libgtk-3-dev libwebkit2gtk-4.1-dev`). Mods are drawn there by a second program, `snowkite-webview`, looked for beside the first: `cargo run` alone does not build it, `cargo build -p snowkite-rune` builds both.

The libraries are declared once, in the two `Cargo.toml`; their licences are in [NOTICES.md](NOTICES.md).

## Run

It runs against a throwaway Snowkite, never against the one you work in (port 4848 is refused). From the root of the repository:

```sh
npm ci && npm run build
node native/tools/serve.ts        # prints a pair link; Ctrl+C removes everything (--every-change: every kind of file)
```

`npm run app:try` does both and opens the window on it, beside the installed app: closing it removes everything.

In another terminal, to get a picture and the accessibility tree without any window (macOS):

```sh
SNOWKITE_PAIR='<the pair link>' native/headless.sh --shot window.png --tree tree.json
```

| Option | |
| --- | --- |
| `--shot <file.png>` | a picture of the window, without the mod's web view |
| `--tree <file.json>` | its elements and accessibility tree |
| `--after <seconds>` | how long the server has to speak first (3) |
| `--size <W>x<H>`, `--theme dark\|light` | the size and appearance of the picture |
| `--script <file.json>` | clicks and keys played before the picture, in Rune's script format |
| `--part <name>` | one piece alone: `graph` (the pipelines, [what was tried](../docs/native/graph.md)), `terminal` (a shell of the first session, [notes](../docs/native/terminal.md)), `picture` (a session's browser, [how it works](../docs/native/picture.md)) or `diff` ([written](../docs/native/diff.md)) |

Without `SNOWKITE_PAIR`, the packaged app joins the Snowkite already on the port (if that one stops within 15 s, as one still closing does, the app starts its own), or starts the `snowkite-server` laid beside it and stops it when it quits ([desktop/server.rs](app/src/desktop/server.rs)). On Windows it does the same in WSL when a distribution was chosen ([desktop/wsl.rs](app/src/desktop/wsl.rs)) or named by `SNOWKITE_WSL`: it installs the server of its version there; a build without `SNOWKITE_VERSION` runs the one at `~/snowkite/current`. To try this from the repository on a throwaway folder, name a server program instead (it gets no key vault, so nothing is asked of the system):

```sh
cargo build --manifest-path server/Cargo.toml --workspace
SNOWKITE_SERVER=server/target/debug/snowkite-server OFFICE_DIR=/tmp/snowkite-try PORT=5050 native/headless.sh --shot window.png
```

To compare with the page, one command starts its own throwaway server, takes the page in a headless Chrome and the window without one, and writes both side by side, at 1440 and 900 px wide, in French and English (macOS):

```sh
node native/tools/pictures.ts --place conversation --out <folder>
```

The places are in `PLACES` of [tools/pictures.ts](tools/pictures.ts): a screen written in the window adds there what brings the window to it.

`headless.sh` builds the `preview` profile (a release that only compiles again what changed; a new worktree starts from the one kept in `~/Library/Caches/snowkite-preview`) with Rune's headless tools and runs it in a sandbox that cannot reach the window server. Use it rather than `cargo run`, which opens a window: a release build without those tools ignores Rune's headless flags, which is why the program refuses `--shot` and `--tree` there.

## What the installed app remembers

At its first start the app, once packaged, copies `window.json`, `out-windows.json` and the page's `poste:` values from the installed app's folder (`open-space` in the system's folder for app data) into its own (`Snowkite`, beside it), then never reads them again. The old folder is only read, so the old app opens it as before, with one exception: signing out of claude.ai also removes what the old app kept of that account (`Partitions/claude-*`). What could not be read is said in one line of `server.log` and tried again at the next start. A build run from its sources does none of this: to try it, give both folders, `SNOWKITE_OLD_DATA` and `SNOWKITE_DATA` ([old_data.rs](app/src/desktop/old_data.rs)).

The tests read a folder written by Electron, as the app was until the native one, with made up data, kept in one file (`app/src/desktop/old_data/fixtures/electron-user-data.json`): `npm install --no-save electron@44.5.1 && node native/app/src/desktop/old_data/fixtures/write.cjs` writes it again.

## The big files

GitHub folds them in a pull request (`.gitattributes`): `core/src/words/{compare,en,fr,words}.rs` are written by `tools/convert-words.ts`, `core/src/help/intl-values.json` by `core/src/help/intl-values.ts` (its header has the command), `core/src/protocol/samples/*.jsonl` are made up messages, and `app/src/desktop/old_data/fixtures/*.json` is the old app's data above.

## How a screen is written

A screen is a folder of `app/src/screens/`, and it is written without touching anything outside it: every screen is already listed in `lib.rs`, with its field of `Snowkite` (named after the folder) and its hooks.

- Its struct keeps what is its own (the cursor of a list, the text being typed). It is made with `Default`. What the server said, and what is open, is read from `app.state`.
- `Place` is the hooks, all doing nothing until written: `view`, `overlay` (a dialog, a menu or a toast over the window, which positions itself), `changed` (the state changed), `heard` (a message as text: every one but those the state alone reads), `poll`, `key`, `ime` and `paste`. The first place that returns true takes a key, a composition or a paste.
- `changed` and `heard` run in the main window. `poll` runs in every window: check `tx.window_key()` when only one should act (`MAIN` is the main one).
- `Panel` is for what there is once per session, several being open side by side and in windows of their own: `of(app, id, cx)`. What it keeps is by id (a map), never one field for "the session".
- A screen never tells another what to do. It calls a function of the state (show a session, close it) and draws from it; the screen concerned does the same. The only calls between screens are the functions that draw, declared as `pub fn` in the folder that owns them. Their signatures are a contract: add one, do not change one.
- What several screens draw the same way is in `kit`, `screens/shared` and `screens/menus`.
- The words, colours, sizes and behaviour are those of the page ([docs/DESIGN.md](../docs/DESIGN.md)). Every control has a name and a role in the accessibility tree and works from the keyboard.
- Tests are headless, in the screen's folder. `testing.rs` has the whole window on news the test gives; `tools/serve.ts` is a real server with made up data.

## What is open and shown

`core/src/state/desk` holds it, for every screen. Read it from `app.state.desk`: `shown()`, `focused()`, `ui()`. Change it with `app.act(tx, |desk| desk.open_settings(true, None, None))`; the functions are those of `desk::Click`.

- A message for the server that needs nothing more is `desk.send(&ClientMessage::..)`: false, with the reason said, when it cannot leave, and what was typed stays.
- The functions of the other pieces (`state.workspace`, `state.list`, `state.teams`) are called through `state.edit(|state, effects| ..)`, then `app.apply(effects, tx)`: what they could not do is said in a toast, and what they keep is remembered.
- A pipeline is launched with `state.launch_team`, a folder's question of trust answered with `state.answer_trust`: both reach two pieces.
- A screen remembers something of its own (a width, a fold) with `desk.keep(key, value)` and reads it with `app.state.desk.kept(key)`, under the page's key.
- The time is given, in milliseconds: `tick(now)` makes toasts go, and answering takes `now` too.
- `PopOut(key)`, `Chime` and `ErrorChime` are changes for the place concerned to act on in `changed`. `presence(visible, here)` says when nobody is looking.
- With nothing ever remembered, a first start shows the first session; after that the windows come back as they were left, even none.

## Colours, sizes and fonts

`app/src/theme` is the look of the page, worked out as the page does. A test reads `src/design/tokens.css` and runs `src/design/themes.ts`: a token added or changed there fails until it is here too (Node is needed for it).

- `app.look.theme.colors` has every colour of the style shown, each with the token it stands for (`colors.rs`). `theme.raised`, `overlay`, `glass` and `menu` are lists of shadows, `theme.terminal` is what a terminal takes. Never a colour written in a screen, nor `rune::tok::theme`, which knows only light and dark.
- `theme::sizes` has the text styles, spaces, radii, heights, icon sizes and `ease(seconds)`. `app.look.choice().thread_text()` is what conversations are written in, `theme::tags` the colours of tags.
- `app.look.choose(Choice::read(preferences), tx)` changes the style, the conversation font and the motion, in every window in the same frame. The size and the width of a conversation are there too (`thread_size`, `thread_width`); nothing sets the density or the size of the rest: like the page's zoom, `look.zoom_by(steps)` makes everything larger (the View menu on macOS; elsewhere Ctrl with `=` or `+`, `-` and `0`, in [keys.rs](app/src/keys.rs)), and the system's own text size counts.
- The fonts are in the program, whole, from [Google Fonts](https://github.com/google/fonts) (`assets/fonts`, with their licence). Code is in JetBrains Mono on every system, where the page takes the system's.

A picture of all of it in one style, with no window (macOS), from `native/`:

```sh
cargo build --example theme_plate && sandbox-exec -f no-window.sb target/debug/examples/theme_plate nord plate.png
```

## The shared controls

`app/src/kit` has each control of the page once: buttons, segmented choices, switch, select, slider, fields, number field, badges, cards, dialog, popover, tooltip, meters, skeletons, panel frame, bar of a view, save note, copy button, scrolling name, resize handle, bar chart, QR code. A screen does not draw one again. Their roles, keys and focus come from `rune_kit::headless`, their look from [docs/DESIGN.md](../docs/DESIGN.md).

- A control takes the theme and keeps nothing: `Button::new("save", words.save).tone(Tone::Primary).on_press(..).build(&app.look.theme)`. What it needs from one frame to the next is a field of the screen: whether it is open, a `TextEdit`, a `Typed` for a number, a `Copied` (whose `poll` the screen calls).
- The key given to a control is the one of the element that has the keyboard; its parts add to it (`<key>-box`, `<key>-close`, `<key>-option-<id>`).
- `Popover` and `select` give their button back and push what is open in a `layer`; `over(page, layer)` puts it over the page. A `Dialog` is an element for the `overlay` hook of `Place`, drawn only while it is open. Mark the action it should start on with `.autofocus()`.
- A view that is empty as a whole, or that waits, is `screens::decoration::ground::empty_in_halo`: the dots move, so they need the window (`app`, `cx`). A row, a box or a search without a match is `kit::frames::empty`.
- `Button::busy` for what is under way (it keeps the keyboard, a press does nothing), `refused(why)` for what cannot act yet, `disabled` for the rest.
- `Autosave` saves an editor by itself. Answer `Saving::Away` when the server is not there: the draft is kept, the note says so, and it is sent when the server is back. `flush` returns false when the editor closes on a draft that is not saved: do not drop it. `Undo` keeps the steps of a value.

A picture of every control in every state, with no window (macOS), from `native/`; a script and `dialog`, `popover` or `select` may follow:

```sh
cargo build --example kit_plate && sandbox-exec -f no-window.sb target/debug/examples/kit_plate classic plate.png
```

## How a piece of state is written

A piece is a folder of `core/src/state/`: a struct with `hear(&Message, &mut Effects)`.

- A message changes only what it touches, and each change is said with `effects.changed(..)`, with a `Change` of the piece's own, so that the places draw no more than that. What the server must be told goes in `effects.send`.
- What a click does is a function of the piece that takes `Effects`; fields stay private.
- Pure Rust: no interface library, no clock and no disk read inside, they are given. Lengths and cuts count UTF-16 units, as JavaScript does.
- `protocol` holds every message of `shared/protocol.ts`, typed, a file for each domain. It grows: a message or a field is added, one that is read is not renamed. A message the TypeScript gains fails `cargo test` until it is here (or ignored with its reason) and has a sample in `protocol/samples` (`client.jsonl` is also checked against the server, `tools/protocol-samples.test.ts`). What may hold a key is a `Secret`, which prints nothing.
- A logic taken from the page brings the cases of its TypeScript test, each with its title in the doc comment of the Rust test.

What is open (windows, project, view, mods, floating browser), what was seen and the drafts are written there as they change, under the page's keys, on a thread of their own ([memory.rs](app/src/memory.rs)). A build run from its sources writes them only when `SNOWKITE_DATA` names a folder.

## Updates

`app/src/desktop/update.rs` reads the releases the Electron app read (`latest-mac.yml`, `latest.yml`), and `latest-linux.yml`: it looks at launch and every hour, downloads, and replaces the app only when the user restarts from it or quits. It uses the system's own `curl`, `ditto` and `codesign`: the new app must meet the running one's designated requirement (identifier and signing team), so an ad hoc build is never updated. On Windows the installer is started with `--updated /S`, and `--force-run` to restart.

Only an installed app looks: a `.app` bundle on macOS; on Windows the folder of the NSIS install, in a build made with `SNOWKITE_VERSION=<the version>` set. On Linux, only the AppImage looks: the new file is copied beside it, its checksum read again at quit, and one move puts it at the same path, so the file keeps the name it was downloaded under. As on Windows, what vouches for it is the checksum of the release, over https. A deb belongs to root and to the system's package manager: it is not updated, and says so when asked. Tried by its tests, never on a real Linux desktop. To try one, serve `latest/download/latest-mac.yml` and `download/v<version>/<zip>` from this computer and start the installed app with `SNOWKITE_UPDATE_FEED=http://127.0.0.1:<port>` (only a server of this computer is accepted).

## Traps of Rune, already met

- `text()` wraps only with `.wrap()`.
- `virtual_rows` needs `.growth(..)` on the same element.
- Keep the same elements around a scroll view: one added beside it mounts it again, at its end.
- Give `.key(..)` to siblings that come and go: an element without one takes the identity of its place.
- A selector of keys names every keyed ancestor, those a library adds included: the field of `auto_grow` is `s-<id>/composer/scroll/message`. In code, `tx.focus_in("s-<id>", "query", ..)`.
- `pin` takes left, top, right, bottom, in this order.
- A field is asked for again (`on_edit`) between a key and `on_input_change`: what it does there must give the same text twice.
- A list that opens needs a width of its own: with only a least and a most, lines that wrap make it too tall.
- A `native_view` enters the window after the frame is drawn, waking nobody: ask with `tx.after_presented`.
- In tests, tap with `pointer_down` and `pointer_up` (`click` settles animations first), scroll with `set_wheel_glide(false)` and `wheel`, or `wheel_event` to reach `on_wheel`.
- Keys are named as the DOM names them (`Enter`, `ArrowDown`).
- A text field's focus is in its `TextEdit`, shared by the windows: what answers a focus move checks `cx.window_focused()`, which a headless test sets with `rt.window_focus(true)`.
- Leave Rune's `retained-paint` feature off until the pinned revision moves past its fault with `virtual_rows` (the test of short conversations side by side tells).
- Never a release build without the `tooling` feature for anything headless: it ignores the headless flags and opens a window.
