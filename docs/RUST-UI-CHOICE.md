# A native interface in Rust: the toolkit and the plan of the move

**The choice is [Rune](https://github.com/anomalyco/rune).** Nothing rules it out: typing with accents and a mod with a menu above it work, tried by hand on a real screen, a selection past the screen works in tests without one, it freezes less and holds less memory than today's React screen, and what it costs to keep up, the weakest point, can be carried with a pinned revision.
**Stays a web view:** mods, the claude.ai pages beside a session, and the HTML pages and PDF files a session sends or saves.
**Phones keep the React page:** Rune should not replace it today, so there will be two interfaces to maintain.
**Tried by hand on one Mac:** accents with a French keyboard's dead key, and the menu over a mod. A Japanese keyboard, Windows and Linux were not tried.

## The rule, condition by condition

Set before the figures: Rune is chosen unless something rules it out, and then it is GPUI. A condition rules it out if it cannot be made to work, or only at too high a cost. "Tried" means run, "read" means taken from code or documentation.

| Condition | What was found | How | Rules Rune out |
| --- | --- | --- | --- |
| Typing with accents | é, dead keys and compositions are kept whole and sent, in [tests of the message box](../prototype/notes/rune-list-composer.md) and in a [phone sized browser](../prototype/notes/phone.md). By hand, accents and the dead key ^ then e work in the message box of the window (macOS 27.2.1). A Japanese keyboard was not tried. | tried, by hand too | no |
| A mod with a menu above it | The real page [runs in a hidden window](../prototype/notes/mods.md). The menu takes its rectangle out of the page, and a click in it reaches the menu. By hand, the menu over the mod is whole and clickable on screen (macOS 27.2.1). Windows and Linux were not tried. | tried, by hand too | no |
| A selection past the screen | A drag [scrolls and copies the whole of it](../prototype/notes/selection-search.md), with no code of ours, up to 10,000 rows or 4 MiB (read). | tried | no |
| Upkeep and licence | MIT. No release, two people write 96 % of it, breaking changes are frequent. See [living with it](#living-with-it). | read, and an old revision built | no |
| Freezes and memory against the React screen | Longest pause 12.9 ms against 63.8, memory after 10 minutes 104 MiB against 804. See [the measures](#the-measures). | tried, without a window | no |

What GPUI would give instead: releases on crates.io, but a mod's web view covers its menus and dialogs unless a second engine is used, more of the desktop features are [left to build](../prototype/notes/desktop.md#count), and a selection is lost when one end scrolls out of view ([its report](../prototype/gpui/docs/REPORT.md)).

## What Rune covers

Made from the notes of the prototypes and from Rune's documentation and widgets ([rune-kit](https://github.com/anomalyco/rune/tree/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-kit-core/src)). **exists**: the widgets are there, our code uses them. **partial**: part of it is there, the rest is real work or an unknown. **to build**: the central piece is not there. **web view**: shown by the system's web view.

Of the 23 groups of screens: 12 exist, 8 partial, 1 to build, 2 stay a web view. Most "exists" are read only.

| Screens (`src/command`) | Rune | Tried | What is there, what is left |
| --- | --- | --- | --- |
| Conversation | partial | tried | Markdown, coloured code, diagrams, selection and search are built. Pictures are not loaded yet. Sent pages and PDF files need a web view. |
| Pipeline graph and room | partial | read | A node graph editor exists. The room, the runs and the dialogs around it are ours. **The graph was not tried.** |
| Terminal | partial | read | Rune draws a grid of cells and has no terminal emulator (`alacritty_terminal` is the candidate). **Not tried.** |
| Session window and layout | partial | read | Docks, split panes, tabs and a sidebar exist. Windows placed by hand are ours. |
| Dashboards and mods | web view | tried | One mod was shown. Charts exist. The rest of the mod kit is to write. |
| Settings | partial | read | Switches, selects, sliders and fields exist. The QR code needs a library. |
| Session list | exists | tried | A list of 2,300 sessions with the keyboard is built. Sections, tags, menus and drag are not. |
| Message box | partial | tried | Text field, compositions and drafts are built. Attachments, pasted pictures, the @ and / lists and dictation are not. |
| Files and code editor | exists | read | A code editor and a tree. |
| Browser view | partial | read | Pictures can be drawn. A live stream and the input sent back are ours. **The live browser picture was not tried.** |
| Automations | exists | read | Forms, tables, dialogs. |
| Accounts and agents | exists | read | Forms, dialogs, progress bars. |
| Board, recap, saved pages | web view | read | Lists and Markdown exist. Saved pages are web pages. |
| Decoration | to build | read | Drawn by hand today: redo it or drop it. |
| Menus, dialogs, popovers | exists | tried | A popover over a web view was tried, menus and dialogs were read. |
| Changes (diff) | exists | read | A diff view, unified or split. **The diff was not tried.** |
| Questions asked in a session | exists | read | Dialogs and inputs. |
| New session | exists | read | Select, combobox, inputs. |
| Search palette and shortcuts | partial | read | Lists, comboboxes and shortcuts exist. The palette is ours. |
| Usage | exists | read | Line and bar charts. |
| Onboarding and news | exists | read | Step by step navigation and dialogs. |
| Notices | exists | read | Toasts and system notifications. |
| Shared helpers | exists | read | Skeletons exist. Rune draws SVG, so the icons can stay. |
| Desktop: windows and their look (1, 2, 3, 22) | exists | read | On Linux Wayland, no window position and no staying on top. |
| Desktop: running in the background (4, 5, 18) | exists | read | Close, Dock, tray, a single instance. |
| Desktop: system menus (6, 7) | exists | read | No native menu bar on Linux. |
| Desktop: notifications and the waiting count (8, 9) | exists | read | Notifications need a packaged app on macOS. |
| Desktop: saved keys and their move (10, 11) | to build | read | The system keychain exists, with a small limit per entry on Windows. Opening the keys sealed by Electron is to write. |
| Desktop: updates, packages, signing (12, 13, 14, 15) | partial | read | Reads today's update feed. No NSIS installer for Windows. |
| Desktop: server process and messages (19, 25) | to build | read | Starting and restarting the server is ours. |
| Desktop: claude.ai pages (17) | web view | read | Whether Google sign-in accepts a system web view is the largest doubt. |
| Desktop: links, files, folders (16, 20, 21) | partial | read | A PDF is shown as page pictures, without a viewer. |
| Desktop: spell check and microphone (23, 24) | exists | read | Both exist. |

The desktop numbers are those of [the note on Electron](../prototype/notes/desktop.md), where each has its cell per system. Screens of work not yet on the default branch (computer use, remote machines) are not counted.

**Phones.** Rune should not take the place of the React page: 23.4 MB to download against 2.8 before compression, the list after 40 s against 5 on a slow network, and a screen reader gets less ([the note](../prototype/notes/phone.md)). This does not rule it out for the desktop.

## The measures

React, GPUI and Rune with the same made up data and scenario, on one Mac ([all figures, and how](../prototype/notes/measures.md)).

| | React | GPUI | Rune |
| --- | --- | --- | --- |
| Longest pause, 8 sessions writing, median of 3 runs (ms) | 63.8 | 11.7 | 12.9 |
| The same in the run of 10 minutes (ms) | 69.4 | 22.9 | 25.4 |
| Pauses over 50 ms in those 10 minutes | 194 | 0 | 0 |
| Memory after 10 minutes (MiB) | 804 | 146 | 104 |
| The same with each frame rendered (MiB) | - | 182 | 142 |
| Typing p95, 8 writing (ms) | 22.6 | 19.5 | 20 |
| Size with what must ship, server on Node (MB) | 314.5 | 157.9 | 180.9 |

The Rune figures are taken without a window, so without the memory of its surfaces and the time to present a frame. Typing is within a frame for all three: it is not a reason to move. Start time is not compared, for the same reason.

## Living with it

From [the note on upkeep](../prototype/notes/upkeep.md), 22 December 2026.

| | Rune | GPUI with GPUI Kit |
| --- | --- | --- |
| Releases | none: a commit is pinned | 9 GPUI Kit releases in two months |
| Marked breaking changes, two months | 10 commits, 11 changelog entries | 25 items in release notes |
| Who writes it | two names, 96 % of the commits | three names, 42 % (GPUI Kit) |
| Crates built, bare app, macOS | 50 | 471 |
| Code to take over if it stops | about 2.2 million lines | about 0.76 million lines |
| Licences to name | MIT, and OFL-1.1 for fonts | Apache-2.0, three MPL-2.0 crates, one NCSA |

The oldest revision of Rune's two months still builds (tried on one example), so a pinned revision goes on working. It gets no fix: a fix means moving forward with everything in between. That is acceptable if:

- the revision is pinned, and moved on purpose, in a change of its own;
- what is not drawing (connection, state, words) stays in a crate without any interface library, as in [prototype/core](../prototype/core), so that changing toolkit costs the screens only;
- a fault of Rune is reproduced in a test before it is worked around. One crash was met ([a scroll view moved in the tree](../prototype/notes/rune-conversation.md)), worked around and not reported;
- Rune's third party notices ship with the app.

Look again if a pinned revision has a fault with no way around it, or if the project stops while such a fix is needed.

## Building with each

Only one piece was built in both at the same time, and not on equal terms: the Rune window was new and empty, the GPUI one existed and moved onto the shared core ([the note](../prototype/notes/core.md#the-two-toolkits-for-this-piece)).

| The shared start | Rune | GPUI |
| --- | --- | --- |
| Time from first line to working | about 6 minutes, after about 5 of reading its source | about 6 minutes, writing the shared core included |
| Failed builds | 1 | 1 |
| Corrections after it built | 2 | 0 |

For the other pieces only Rune has figures. GPUI's list, message box, conversation and bench were written earlier and not timed, and its mod is the one of the earlier prototype.

| Piece, in Rune | Minutes to working, after minutes of reading | Failed builds | Corrections after it built |
| --- | --- | --- | --- |
| [Session list and message box](../prototype/notes/rune-list-composer.md) | 4, after 8 | 1 | 4 |
| [Conversation](../prototype/notes/rune-conversation.md) | 55, about 20 of them reading | 2 | 4 |
| [Mod with a menu](../prototype/notes/mods.md) | 12, after 5 | 3 | 2 that matter |
| [Selection and search](../prototype/notes/selection-search.md) | 20, reading included | 1 | 1 |
| [Bench](../prototype/notes/bench.md) | 4, after 6 | 1 | 2 |
| [Web build](../prototype/notes/phone.md#the-work) | 10, after 5 | none in Rust | 4 |

Failed builds do not count tests written before the code.

**Tests without a window: both can.** Each has tests that press keys and clicks and read the accessibility tree without opening a window. For a picture of the whole screen, Rune needs no window server at all, while the GPUI prototype draws a hidden window.

## The server

**Straight to Rust, with no step through Bun.** Bun runs today's server and packs it as one program, but what ships is 18 MiB bigger than with Node (145.3 against 127.1) and 28 MiB bigger to download. It holds about 25 to 31 MiB less memory when idle (the note and [the later measures](../prototype/notes/measures.md#the-server-on-node-and-on-bun)), with the same delay, and needs four changes, its terminal library among them ([the note](../prototype/notes/server-bun.md)). The work would be thrown away once the server is in Rust. A server in Rust was not built or measured.

**The Codex adapter and Playwright need Node either way.** Under Bun the packed program can pose as Node (tried for the adapter's first request and Playwright's server; `npx` is not there). A server in Rust has no Node of its own: it has to use the one on the computer, or fetch one when the user turns such a feature on. Neither was tried. With that server, no Node ships in the install.

**When.** At the same time as the interface, on a branch and in a pull request of its own. The messages, HTTP addresses, MCP tools, port and files stay as they are, so the Rust server serves today's page and the new interface runs on today's server, and either can be merged first. Until the Rust server is in, the native app ships Node and starts today's server. Today's `server/` is 32,697 lines: it is planned on its own and is not in the hours below.

## The plan of the move

One branch and one pull request for the whole interface. The new code lives in `native/`: `native/core` (from `prototype/core`, without any interface library) and `native/app` (from `prototype/rune`).

- **Side by side.** The native window is one more client of the same server. The Electron app and the page stay as they are on the branch until the last steps, and users see no change before the switch.
- **At the same time.** What is in one table below can be built at once: no two rows share a file. A step starts when the one before it is in, except the desktop, which runs beside the screens. Within a row, each part takes its own files.
- **Sizes.** From the lines of today's code: one L for up to 1,000 lines, M up to 500, S up to 200, one size up for an unknown. Build time per part as measured here: S 9 minutes, M 20, L about an hour. Trying on a lit screen, review and waiting are not in it.
- **If a step fails.** A piece of the first step that cannot be made to work stops the move there, before the rest is built.

### First: what was not tried

The four pieces that could bring a bad surprise, in the prototype, at once.

| Piece | Size | Files |
| --- | --- | --- |
| Graph canvas: pan, zoom, cards, links, handles | L | `prototype/rune/src/parts/graph.rs`, `prototype/core/src/graph.rs` |
| Terminal on an emulator: colours, resize, selection, paste | L | `prototype/rune/src/parts/terminal.rs`, `prototype/core/src/terminal.rs` |
| Live browser picture, clicks and keys sent back | M | `prototype/rune/src/parts/picture.rs`, `prototype/core/src/picture.rs` |
| Diff matching what the page shows | M | `prototype/rune/src/parts/diff.rs`, `prototype/core/src/diff.rs` |

### The frame, alone

It moves the prototypes into `native/`, declares every library and creates every file named below, empty, so that the later parts never touch a shared one.

| Piece | Size | Files |
| --- | --- | --- |
| Crates, window, layout, one empty module per screen and desktop row | L | `native/Cargo.toml`, `native/Cargo.lock`, `native/core/src/lib.rs`, `native/app/src/lib.rs`, `native/app/src/main.rs`, `native/app/src/screens/mod.rs`, `native/app/src/desktop/mod.rs` |

### The shared base

| Piece | Size | Files |
| --- | --- | --- |
| State (`src/state`, 6,534 lines) | L L L L L L L | `native/core/src/state/` |
| Connection and helpers (`src/net`, `src/link`, `src/lib`, 2,072 lines), and a test that fails on a message of `shared/` the Rust side neither reads nor names as ignored | L L L | `native/core/src/net/` |
| Theme, colours and shared controls (`src/design`; each screen writes its own styles) | L L | `native/app/src/theme/`, `native/app/src/kit/` |
| Words in both languages, converted by a script | M | `native/core/src/words/`, `native/convert-words.ts` |
| Keyboard and accessibility | M | `native/app/src/keys.rs`, `native/app/src/access.rs` |

### Screens used by the others

| Piece | Size | Files |
| --- | --- | --- |
| Menus, dialogs, popovers | L | `native/app/src/screens/menus/` |
| Shared helpers | M | `native/app/src/screens/shared/` |
| Notices | M | `native/app/src/screens/notices/` |

### The screens of the four pieces

| Piece | Size | Files |
| --- | --- | --- |
| Terminal | M | `native/app/src/screens/terminal/` |
| Browser view | L | `native/app/src/screens/browser/` |
| Changes (diff) | M | `native/app/src/screens/changes/` |
| Pipeline graph and room | L L L | `native/app/src/screens/pipelines/` |

### The screens of every day

| Piece | Size | Files |
| --- | --- | --- |
| Session list | L L | `native/app/src/screens/sessions/` |
| Conversation | L L | `native/app/src/screens/conversation/` |
| Message box | L M | `native/app/src/screens/composer/` |
| Questions asked in a session | L | `native/app/src/screens/questions/` |
| New session | L | `native/app/src/screens/new_session/` |
| Session window and layout | L L L | `native/app/src/screens/window/` |

### The other screens

| Piece | Size | Files |
| --- | --- | --- |
| Settings | L L M | `native/app/src/screens/settings/` |
| Accounts and agents | L M | `native/app/src/screens/accounts/` |
| Automations | L M | `native/app/src/screens/automations/` |
| Dashboards and mods | L M | `native/app/src/screens/mods/` |
| Files and code editor | M | `native/app/src/screens/files/` |
| Search palette and shortcuts | L | `native/app/src/screens/palette/` |
| Usage | L | `native/app/src/screens/usage/` |
| Board, recap, saved pages | L | `native/app/src/screens/board/` |
| Onboarding and news | L | `native/app/src/screens/onboarding/` |
| Decoration | L S | `native/app/src/screens/decoration/` |

### The desktop, beside the screens

| Piece | Size | Files |
| --- | --- | --- |
| Desktop: windows and their look (1, 2, 3, 22) | M | `native/app/src/desktop/window.rs` |
| Desktop: running in the background (4, 5, 18) | M | `native/app/src/desktop/background.rs` |
| Desktop: system menus (6, 7) | S | `native/app/src/desktop/menus.rs` |
| Desktop: notifications and the waiting count (8, 9) | M | `native/app/src/desktop/notify.rs` |
| Desktop: saved keys and their move (10, 11) | L | `native/app/src/desktop/keys.rs` |
| Desktop: updates, packages, signing (12, 13, 14, 15) | L L | `native/app/src/desktop/update.rs`, `native/package/` |
| Desktop: server process and messages (19, 25) | M | `native/app/src/desktop/server.rs` |
| Desktop: claude.ai pages (17) | L | `native/app/src/desktop/claude_pages.rs` |
| Desktop: links, files, folders (16, 20, 21) | M | `native/app/src/desktop/files.rs` |
| Desktop: spell check and microphone (23, 24) | S | `native/app/src/desktop/input.rs` |
| Mods' web view on Windows and Linux | L | `native/app/src/desktop/webview.rs` |

### The switch

After everything above.

| Piece | Size | Files |
| --- | --- | --- |
| The page for phones and browsers loses what only the Electron app used | M | `src/` |
| The Electron app goes out, the native app takes its place | M | `desktop/`, `electron-builder.yml`, `package.json` |
| Guides in both languages | M | `docs/guide/`, `README.md` |
| Speed and size measured against today's app | M | `docs/native-measures.md` |

### What arrived meanwhile

Last, and one feature at a time.

| Piece | Size | Files |
| --- | --- | --- |
| The default branch merged in, each new feature of `src/`, `desktop/` and `shared/` listed and carried over | L | `native/` |

In all: 72 parts (3 S, 23 M, 46 L), about 54 hours of building. The last step counts for one L and is a floor: it is sized again from the list, and computer use and remote machines alone will add to it.

**How features merged meanwhile are followed.** The plan notes the commit of the default branch it was made from. That branch is merged into the work at the end of each step, where the test on `shared/` messages names what the Rust side does not know yet. Before the switch, `git log <that commit>..origin/main -- src desktop shared` gives the list, and each line ends as carried over or not needed. Features that land after the pull request opens are carried before it merges. The fewer changes the interface takes while the move lasts, the shorter this step.

**The page stays.** Phones, and a browser opened on the server, keep the React page from `src/`. A feature seen on a phone is then written twice.

## Not tried

- The graph, the terminal, the live browser picture and the diff, in Rune or in GPUI.
- A server in Rust.
- The same pieces built in both toolkits under the same conditions: the times and corrections above do not say which one is faster to build with.
- A Rune window on a lit screen, beyond two checks by hand: accents and the menu over a mod. Every figure and automated test is taken without a screen.
- Windows and Linux: nothing built or run. On Linux Wayland a window cannot show a mod, with either toolkit.
- A real phone, and a screen reader on any of the native windows.

## What needs a lit screen or a real phone

Accents with a French keyboard's dead key and the menu over a mod, whole and clickable, were tried by hand on one Mac and work. Left to try:

1. A Japanese keyboard in the message box.
2. The rest of [the checks on a mod](../prototype/notes/mods.md#checks-for-a-person-on-a-lit-screen): the page following a resize, closing the menu, typing in the mod.
3. A selection dragged past the screen with a trackpad.
4. Pauses and memory of a real window, on the same scenario.
5. VoiceOver through the list, a conversation and the message box.
6. A claude.ai page in a system web view: does the Google sign-in go through.
7. The keys sealed by the Electron app opened by a native one, with a made up key.
8. On a Windows computer: a mod with its menu, and the update from the installed app.

Nothing needs a real phone for this choice, since phones keep the React page. To look at Rune on phones again, start from [this list](../prototype/notes/phone.md#for-a-real-iphone-to-confirm).
