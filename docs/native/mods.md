# A mod in the Rune window, with a menu above it

Tried on macOS (Apple silicon), Rust 1.100.1, Rune at `42a2073936bd98a4bc24c3029bb7245ebdb3808e`, wry 0.57.4. "Tried" means run here; "read" means taken from the documentation or the source.

The demo mod of the throwaway server is shown in the right panel: a `WKWebView` made by wry inside a `native_view` of Rune, fed by the kit stand-in of `native/core`, under a header with a menu (reload the mod, hide or show it). No menu or dialog of Rune was ever seen above a page on a screen: see the checks at the end.

## Run

```sh
cd native && cargo test --workspace
# against node native/tools/serve.ts, which prints the pair link
ATRIUM_PAIR='<the pair link>' ATRIUM_MOD_PROOF=/tmp/mod cargo run -p atrium-rune --example mod_hidden
```

The second command makes a window that is never shown (and quits if one is), drives the real page and writes what it saw, with its picture in `mod.png`. Its last line asks for the mod to be removed: move `mods/demo` out of the server's `office` folder within 20 seconds, or it ends with an error there.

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
- Asking to be told when the frame that holds a new page is on screen (`Tx::after_presented`), then waking the window. Rune puts the holder in the window after that frame's `poll` and wakes nothing, so a mod added on a quiet server stayed an empty place (read, `rune-shell/src/native_view/macos/mod.rs`, `sync_draws`). That the request is made is tried headless; that the page then appears in a shown window is not.
- The menu, from the kit's `Popover` and two buttons. The kit's `Menu` needs the feature `menu` of `rune-kit`; with it, arrow keys and typeahead would come too (read). The two buttons were not tried with a keyboard.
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
- Only the first mod, and of the kit only theme, sessions and size, as in the GPUI window.
- A frame from another site inside a mod stays empty (the limit written in `native/core`).
- The mod in a browser build is not written: the panel says it cannot be shown. Rune gives a `<div>` there where a frame could go (read, `rune-shell/src/native_view/mod.rs`, `attach_element`).
- The `wasm32` build still passes (tried).

## The other systems (all read, nothing built)

Rune files are under `crates/rune-shell/src/native_view/`, wry files under `src/` of wry 0.57.4.

- **Windows.** Rune's holder is a child `HWND` and cuts what is above it with `SetWindowRgn` (`windows/backend.rs`, `apply_region`); wry makes a WebView2 inside a Win32 handle (`webview2/mod.rs`, `new_as_child`). The code should allow the same panel with the same cut. To redo: wry tells of a dead page process on Apple systems only (`lib.rs`, `WebViewBuilderExtDarwin`), and the GPUI report says scripts given to WebView2 reach its frames too, so the stand-in needs a guard.
- **Linux X11.** Rune gives an Xlib window when the display is Xlib and cuts with the X SHAPE extension (`linux/x11.rs`); wry accepts that handle (`webkitgtk/mod.rs`, `new_x11`). But wry wants `gtk::init` and GTK's loop pumped beside the window's (`lib.rs`, `build_as_child`), and Rune pumps none: a `gtk` dependency and a call at each frame, plus WebKitGTK installed.
- **Linux Wayland.** No mod. wry refuses any handle but Xlib (`webkitgtk/mod.rs`), and Rune says WebKitGTK cannot attach to its surface (`linux/mod.rs`). Even another engine would be hidden whole, not cut, while anything is drawn above it (`linux/plan.rs`, `WaylandHideReason::Occluded`). A window with mods would have to run through XWayland.

## Checks for a person, on a lit screen

Start a shown window against the throwaway server: `ATRIUM_PAIR='<the pair link>' cargo run --manifest-path native/Cargo.toml -p atrium-rune`.

1. The mod is in the right panel, under its name, and follows the window when it is resized.
2. With the window left alone on a quiet server, add or change a mod, then reload it from the menu: each time the page appears without moving the mouse or typing.
3. "Menu" opens over the page: the menu is whole, the page still shows around it, no flash.
4. A click on a menu item that lies over the page reaches the menu, not the page.
5. With the menu open, a click in the page closes it. Escape closes it too.
6. A click in the field of the page, then typing, accents and dead keys included. Tab goes from the window into the page and back out.
7. "Hide the mod" takes the page away, "Show the mod" brings it back as it was.
8. The system switched between light and dark: the page follows.
9. VoiceOver reaches the content of the page.
10. A link in a mod opens in the browser.
