# The live browser picture in Rune

Measured on macOS (Apple silicon), Rust 1.100.1, Rune at `42a2073936bd98a4bc24c3029bb7245ebdb3808e`. "Tried" means run here; "read" means taken from the documentation or the source.

**It works in Rune.** `--part picture` shows the open session's browser and sends the clicks, drags, scrolls, keys and accents back to the page. The picture of the Mac app its agent uses is in the session's window.

## Figures (tried)

One minute of a page that redraws at every frame (1920 × 1080, 300 moving boxes with text), a window of 1200 × 800 points at scale 2 drawn on the GPU without a screen. The computer was busy with other work (load average 13 to 15).

| | |
| --- | --- |
| Pictures shown in 60 s | 3,550 |
| Drawing a new picture (upload and draw) | median 3.4 ms, 95th 7.2 ms, worst 28.4 ms |
| From the page's own drawing to the window's | median 17 ms, 95th 39 ms, worst 208 ms: 2 pictures in 100 took over 50 ms (Chrome's screencast, the server, the decoding and the drawing) |
| Memory of the window's process, the GPU's included (another run) | 282 MB after 6 s, 290 MB after 24 s, 291 MB from 36 to 54 s |

At a load average of 30, one run had a single drawing of 79 ms: the test fails above 50 ms, so read its figures with the load beside them.

## What Rune gave (tried)

- `Pixels`: a picture replaced from any thread and drawn by the next frame, without the view being built again, in the same buffers.
- `on_drag` with the click count, so that a double click is one; `pointer_buttons` for the right and middle buttons; `on_wheel`.
- `Tx::physical_key` and `on_physical_input`: the code of the key itself, so one pressed with shift is let go whatever it is called once shift is up (`!` then `1`, `°` then a dead `^`).
- `ime_cursor` and `App::on_ime`: dead keys and compositions for an element that is not a text field.
- A headless runtime to press, drag, scroll and compose in tests, and a stepper on the GPU for the figures and pictures.

## How it is built

- One thread reads the multipart stream, another decodes (`zune-jpeg`, `zune-png`): when decoding or drawing is late, pictures are skipped and only the newest is shown.
- The stream has no lengths, so a picture ends where the next one's headers start. Its `Content-Type` can be the one of the picture before: the first bytes say what it is.
- The view is asked over HTTP/1.0, so that the server sends it as it is, not in chunks.
- A view that ends says the browser is closed and offers "Reopen" (for the session's own browser, or one still running). A browser that is started again is shown by itself.
- Leaving the picture, or the view, lets go of the buttons and keys still held on the page.
- Cmd+Q, W, H and M stay the app's. Cmd+V sends the text of the clipboard.

## The screen of a simulator

The panel of the simulator reads `/simulator/<device>/view` through the same thread and decoder (`Source::Simulator`), for iOS and Android alike. What differs, in [screens/simulator/view/screen.rs](../../native/app/src/screens/simulator/view/screen.rs):

- The device draws a picture for whoever asks, so none is asked for a screen nobody sees: another view of the session, a window covered, minimised or hidden.
- A picture that ends, or does not come within 10 seconds, is asked again by itself three times, a second apart. Then the panel says it was cut and offers to start it again.
- Touches are fractions of the screen as shown; the server turns them. An iPhone held sideways sends its picture upright, so the window turns it; an Android device turns its own.
- A finger still down when the screen leaves the window is lifted. Keys are sent whole: none is ever held.
- A pasted text longer than the server takes at once goes in pieces.

Tried against a made up server, not a real simulator: Xcode is needed for one.

## What is missing or not tried

- Not built: the pointer taking the shape the page gives it (the page in a browser does not do it either).
- The Mac apps picture was tried against the fake Mac of the tests, not a real one.
- A server that stops answering without closing leaves the last picture in place; after 45 seconds the window says the server is gone.
- A dead key, a Japanese keyboard, the system clipboard, VoiceOver and a window on screen were not tried: composition and paste were given to the headless runtime.
- Linux, Windows and touch: not tried.

## Try it

```sh
cd native && cargo test --workspace
npm ci && npm run build && node native/tools/serve.ts    # from the root; prints a pair link
# in another terminal, from native/, with a Chrome installed (it is run headless, on made up pages of this computer)
SNOWKITE_PAIR='<the pair link>' cargo test --release -p snowkite-rune --features tooling --lib real_browser -- --ignored --nocapture --test-threads=1
```
