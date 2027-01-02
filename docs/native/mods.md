# The mods in the native window

Several mods at once, each in its window (left free, docked in the grid of the sessions, on the whole page, or taken out), and the dialog that makes, opens, sets and deletes them: `native/app/src/screens/mods/windows`. Each page is a web view of the system made by wry inside a `native_view` of Rune (`page.rs`), and reaches only what `native/core/src/state/workspace/modpage.rs` answers: the whole of the kit.

- A page is loaded once and kept while its window moves, is docked, or waits behind another page. Folding its window lets it go, as in the page.
- A page whose process dies is loaded again by itself; one that dies twice in a row says so, and its refresh button tries again.
- What a page keeps in its own `localStorage` is there at the next start, where the window remembers what is open; on macOS apart from everything else, each mod under its own address. Not on Linux yet: what is saved through the kit is.
- A page reaches the service of its mod (Jira, Linear, Sentry, GitHub, GitLab) by the name of an operation, 128 KiB of arguments at most, and hears the answer to its own calls only. It names neither an address nor an account, and never sees the key of an account: the user connects the mod, in the window's own dialog, and the server makes the call. Only the values typed there in place of an account are read by the page, as its other variables.
- A mod that asks to change files outside its folder has, in place of its page, their real paths with Allow and Not now; its settings list them and take a yes back. The page is loaded again after each answer.
- Behind a dialog a page is out of sight, its window stays (a view of the system is drawn over what Rune draws).

## Run

```sh
cd native && cargo test --workspace
# against node native/tools/serve.ts, which prints the pair link and where its data is
SNOWKITE_PAIR='<the pair link>' SNOWKITE_MOD_OFFICE='<its data>/office' SNOWKITE_MOD_PROOF=/tmp/mod SNOWKITE_DATA=/tmp/mod-data cargo run -p snowkite-rune --example mod_hidden
```

The second command makes a window that is never shown (and quits if one is) and drives two real pages of its own at once. Tried on macOS (Apple silicon), wry 0.57.4: the look and the four kinds of data, variables given to one and not told to the other, the store, the refresh, a pipeline asked for; Snowkite's own address and the other mod's cannot be read, nor gone to; the process of one page ended, which is loaded again while the other stays; one mod removed while shown. Run again with `SNOWKITE_MOD_AGAIN=1`, it finds what the first run saved.

What follows was written when the first page was put in the window, for the choice of the toolkit.

## The two toolkits, for this piece

| | Rune | GPUI |
| --- | --- | --- |
| Work | built here | nothing built: what its report already says |
| Time from first line to working | about 12 minutes to the real page answering, 6 of them the first debug build; about 5 minutes of reading Rune's source came before | not measured |
| Failed builds, not counting tests written first | 3 (the kit's `Menu` is behind a feature the manifest does not turn on, `Placement` is not at the root of `rune`, a quoting slip) | not measured |
| Corrections after it built | 2 that matter: a hidden window never draws, so the holder of the page never entered it; in a shown window a new page would have waited for unrelated news (read) | not measured |
| Lines | 412 in `modview.rs` and 251 of tests, 201 to drive the real page, 28 to start the hidden window | not measured |

**GPUI** (read, the GPUI report, in commit `21df56f7`, not in this tree): a mod is shown, themed, fed with the sessions, and counts a scripted click and key, but the web view is laid over the window, so menus, dialogs and tooltips go under it and it is not clipped when scrolled. The fork `gpui-fast` fixes that on macOS and Linux, not on Windows, at the price of a second engine. Rune does this itself.

## What Rune gave

- `native_view`: a place in the layout that holds an `NSView`, and hands its window handle to wry (tried).
- The cut for what is drawn above. With the menu open, the draw list of the headless runtime carries the menu's rectangle to give up, and the mask Rune's own code makes of it (the one macOS and Windows apply) takes a click in the menu and leaves the rest to the page (tried headless). That AppKit then applies it on screen is read, not tried.
- A view behind a modal is hidden whole (read). So the menu must not be modal: the kit's popover with no scrim does it (tried headless).
- Headless tests find the place, its rectangle and what covers it, with no web view and no window.

## What had to be built

- Making the web view once the holder is in a window. wry panics on a view that is not in one (read, `src/wkwebview/mod.rs`, `ns_view.window().unwrap()`), and Rune puts it there at the first drawn frame.
- Asking to be told when the frame that holds a new page is on screen (`Tx::after_presented`), then waking the window. Rune puts the holder in the window after that frame's `poll` and wakes nothing, so a mod added on a quiet server stayed an empty place (read, `rune-shell/src/native_view/macos/mod.rs`, `sync_draws`). That the request is made is tried headless; the page was seen by hand in a shown window, on one Mac (a mod added on a quiet server is check 2 below, not tried).
- The menu: the window's shared one, made of the kit's `Menu`, with arrow keys and typeahead.
- Closing the menu on a click in the page: Rune hears nothing of it (read), so the page tells a mouse button going down (tried with a scripted event, not with a mouse).
- A line when no page comes: wry reports a load that ends, not one that fails, so after 10 seconds without one the panel says so (tried with a closed port).
- A line when the process that draws the page dies, and the reload that brings it back (tried by ending that process).
- Telling the page its theme and sessions, as in the GPUI window, from the frame's `poll`.

## What is tried

In the hidden window, against the throwaway server with 2,300 sessions:

- the page says "Theme received." and "Sessions received: 2300";
- a scripted `click()` and a `keydown` made in the page are counted by its own handlers ("Clicked 1 times", "Key: a"); no real mouse or keyboard event was sent;
- WebKit's own picture of the web view shows the same;
- a scripted mouse press in the page closes the open menu;
- its process ended: "The mod stopped. Reload it from the menu.", and a reload asks for theme and sessions again;
- an address nothing serves: the panel says the mod is not loading;
- the mod removed while shown: "No mod", no crash.

Headless: a server without a mod gives "No mod"; a mod removed or replaced drops the page and closes the menu; a server that stops leaves the line at the top of the window.

The hidden window is not quite a shown one: Rune draws no frame there (tried: the holder was still outside the window after 20 seconds), so the proof puts the holder in the window itself. Where Rune places it, hides it and cuts it on screen is therefore not covered by that run.

## What is missing

- The menu's shadow falls under the page where it overlaps it: only its rectangle, with its corners, is given up (read).
- A frame from another site inside a mod stays empty (the limit written in `native/core`).
- The mod in a browser build is not written. Rune gives a `<div>` there where a frame could go (read, `rune-shell/src/native_view/mod.rs`, `attach_element`).

## Linux

The page is drawn by a second program, `snowkite-webview` (`native/app/src/bin/`), which Snowkite starts for each page and finds beside itself. It puts a WebKitGTK view (wry) in the X11 window Rune holds for the panel, so Rune's cut, hiding and clipping apply to it. One JSON a line goes each way (`desktop/webview.rs`); the page's address is given on its input, not among its arguments. On Linux wry does not say which frame sends a message, and every frame has the channel: the window's own scripts, which run in the page only, begin what they send with a secret made for that page, and the rest is not heard.

Why a program of its own and not a loop of GTK turned at each frame:

- Snowkite then asks the system for no GTK and no WebKitGTK to start, and says in the panel which library is missing (release build: `libc`, `libm`, `libgcc_s` only; a debug build still links them, rustc sharing generic code with wry's own objects).
- A page that dies or hangs takes nothing with it, and a window left alone is not woken to turn another toolkit's loop.

On a Wayland desktop with X11 beside it (XWayland), the window is drawn through X11 when pages can be drawn (`choose_display`): `WAYLAND_DISPLAY` is blank while the window chooses and is given back at the first frame, for the browser and the other programs started from Snowkite. Without X11 the panel says mods need it. The helper runs with `WEBKIT_DISABLE_DMABUF_RENDERER=1`: with that renderer, what the menu had covered stayed black (tried under Xvfb, not on a real GPU).

Tried in a container, under Xvfb with Openbox, against the throwaway server, release build, mouse and keys sent by `xdotool`: the page gets theme and sessions; a click and keys reach it and the keyboard goes back to Snowkite's message box; the menu is cut out of the page and closes by its button, Escape or a press in the page; hide, show, reload, window resize, mod removed and put back; its web process killed and the helper frozen are both said; a link goes to the browser and a redirect out of the mod is refused; the helper ends with its page and with Snowkite; without WebKitGTK the panel says so and the rest works; with a Weston session beside Xvfb the window takes X11. At 192 dpi the page follows the window, but fields and buttons with no style of their own come out bigger (WebKitGTK's).

Not tried: a real desktop and GPU, a real compositor's XWayland, input methods and dead keys in the page, a screen reader.

The Linux packages put `snowkite-webview` beside `snowkite`, and the deb depends on `libwebkit2gtk-4.1-0`.

## Windows

The panel makes the WebView2 itself, as on macOS. What differs is in `desktop/webview.rs`:

- WebView2 gives the window's scripts to every frame: they do nothing outside the mod's own page.
- A dead browser or page process is said, from `ProcessFailed`.
- A child WebView2 does not follow its holder: it is given the size of its place, as the page on Linux is.
- Its files go under `%LOCALAPPDATA%\Snowkite\WebView2`; without the runtime the panel says so.

Unlike macOS, a frame from another site inside a mod is not refused (WebView2's navigation handler hears the page only), as in the browser.

Built and linted for `x86_64-pc-windows-msvc` from a container; never run.

## Checks for a person, on a lit screen

Start a shown window against the throwaway server: `SNOWKITE_PAIR='<the pair link>' cargo run --manifest-path native/Cargo.toml -p snowkite-rune`.

1. Two mods are open at once, one docked and one left free, each under its name, and follow the window when it is resized.
2. With the window left alone on a quiet server, change a mod's page: it is loaded again without moving the mouse or typing.
3. "⋯" opens over the page: the menu is whole, the page still shows around it, no flash (done on one Mac).
4. A click on a menu item that lies over the page reaches the menu, not the page.
5. With the menu open, a click in the page closes it. Escape closes it too.
6. A click in a field of the page, then typing, accents and dead keys included. Tab goes from the window into the page and back out.
7. A free mod carried over the grid docks there, and carried out of it floats, its page still loaded.
8. The system switched between light and dark: the page follows. Cmd+ and Cmd- make it larger and smaller with the rest.
9. VoiceOver reaches the content of the page.
10. A link in a mod opens in the browser.
