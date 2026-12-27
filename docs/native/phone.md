# Rune in a phone browser

A record of a trial: no web build of the window ships, phones use the React page.

The Rune window, built for the web and opened at a phone's size (390 × 844, touch, 3 pixels per point) in a headless Chrome 159 on macOS (Apple silicon), beside the React page, against the same throwaway Snowkite with 200 made-up sessions. Rune at `42a2073936bd98a4bc24c3029bb7245ebdb3808e`, 22 Dec 2026. "Tried" means run here; "read" means taken from the documentation or the source. No real phone, no Safari.

The web build, and `measure.ts` which gives the figures below again with the screen reader trees and the pictures, are in commit `21df56f7`, not in this tree.

## The answer

**Rune should not replace the React page on phones today.** What a finger does works. The price is the download: about ten times that of the React page, and a list that shows after 40 s instead of 5 on a slow network. That does not go away with more work on our side: the smallest build made here is still about nine times the React page. A screen reader also gets less. If Rune draws the desktop window, phones should keep the React page.

## What it costs to download

Until the list shows, in MB (millions of bytes):

| | raw | gzip | Brotli | list after, slow 4G |
| --- | --- | --- | --- | --- |
| React page | 2.8 | 0.75 | 0.60 | 5 s |
| Rune, default build | 23.4 | 9.3 | 6.4 | 40 to 48 s (three runs) |
| Rune, `--opt` | 21.4 | 9.2 | 6.6 | 41 s |
| Rune, `--size` | 19.4 | 7.6 | 5.5 | 35 s |

- After the walk below (a conversation opened and written to) the React page had fetched 3.3 MB raw (0.73 Brotli), the default Rune build 24.7 (7.0).
- Slow 4G is 150 ms there and back and 1.6 Mbit/s down, on an empty cache. Both pages were served with Brotli by the bench's own server. Snowkite itself compresses nothing today (read, `server/http.ts`): served as it is, it is the raw column that travels.
- Whether this Chrome slows the WebSocket too was not checked.
- With most of Rune's features switched off (no mermaid, code colours, pictures, video, spelling) and `--size`, the program and its script are 15.3 MB raw, 4.4 Brotli, against 18.6 and 5.4 with them: about 1 MB less. The list still showed. That was a throwaway build, not one of the branch.
- The program is one file: each new version of Snowkite would download it whole again (read).
- The time a phone takes to compile 20 MB of WebAssembly, and the memory it then holds, were not measured.

## What a finger does (tried, both pages)

| | React | Rune |
| --- | --- | --- |
| The list scrolls under a finger | yes | yes, and glides further |
| A tap opens a conversation, back returns to the list | yes | yes, the phone's own back too |
| Back from the list leaves the page, however many conversations were opened | not tried | yes |
| A reload while reading shows the same conversation, and so does a link to it | not tried | yes |
| The conversation scrolls under a finger | yes | yes |
| A message with é and a Japanese composition is sent whole | yes, with its button | yes, with Return |
| Server gone: said, the text stays in the box, sent only when asked again | not tried | yes |
| Page frozen, as out of sight, while the server is gone: comes back by itself | not tried | yes |
| Without WebGPU | not concerned | the page shows, drawn by the processor (its speed not measured) |
| The program does not load | not tried | the page shows the error |

The composition is the one a headless Chrome is told of, not a phone's keyboard.

## What a screen reader is told (Chrome's accessibility tree, tried; no VoiceOver)

| | React | Rune |
| --- | --- | --- |
| Around the screen | banner, main, navigation, complementary | one `application`, no landmark |
| The list | heading "Sessions", a list of buttons | a list box "Sessions" (twice in the tree), options named by title, name and state; no heading |
| The conversation's title | heading | heading |
| The conversation | the whole thread: 114 headings in the one opened | only the messages on screen: 8 articles, 5 headings |
| Buttons on the conversation | back, send, dictate, copy and others | back only |
| The message box | named after the session | "Message" |

The third line from the end is the serious one: what is scrolled out of view does not exist for a screen reader, since the list builds only the rows in view.

## The work

| | |
| --- | --- |
| Time from the first line to the list drawn in a browser | about 10 minutes, after about 5 of reading Rune's web notes and script |
| Failed builds | none in Rust; 2 type errors in the TypeScript |
| Corrections after it built | 4, below |
| Lines, without tests | the phone layout 146, the browser's WebSocket 87, the server 138, the build script 37; the measure 355 |
| Tests | 11 of the layout (headless, without a window), 9 of the server, and the walk of `measure.ts` |

1. A tap on a row of the list is not heard by what surrounds it: the list tells the page which was tapped (two lines in `list.rs`).
2. The page took note of an open socket a moment too late. What the first message made it ask was refused, so after a reconnection the conversation stopped moving, without a word. Found by using it, then held by the walk.
3. The `--opt` build did not load: the `wasm-opt` of Debian bookworm (version 108) writes a program the browser refuses. The script builds version 116 instead.
4. The address said that a conversation was read, not which one, and the button back added a step to the history. A reload showed the first session, ready to be written to, and the phone's back walked the closed conversations again. The address now names the session (`#session=`, as the React page's links do) and the button steps back.

## What Rune gave (tried)

- A web build from one script of its own, and the same views in the browser as in the window: the list, the conversation with its Markdown and the message box are drawn by the same code.
- A hidden text field that brings up typing, keeps a composition until it is finished, and takes Return as the window does.
- A mirror of the screen in the page's own elements, which is what a screen reader reads.
- Touch scrolling with momentum, the phone's back gesture through the address, the drawing by the processor when there is no WebGPU.
- Headless tests of the narrow layout.

## What had to be built

- A layout of one thing at a time under 700 px, and the way back.
- The WebSocket of the browser (the shared crate's runs on a thread).
- A server for the page on this computer, and a container that builds it.

## What is missing on a phone

Buildable, none of it built here:

- No button to send, and no way to make a new line from a phone's keyboard: Return sends.
- What is typed and not sent is lost when the page is reloaded, which phones do to pages out of sight. The React page keeps it (read, `src/state/drafts.ts`).
- A linked phone cannot use it: under its https address the server asks for a proof signed by the device, which this page does not give (read, `src/net/connection.ts`). Notifications, the offline page and installing are not there either.
- A page opened without the pair link says the server is gone, not that the browser is not paired.
- No words in the empty message box.
- A phone turned sideways (844 × 390) gets the three columns of the window, made for a desktop: the layout goes by the width alone.

## For a real iPhone to confirm

1. It opens in Safari at all, with WebGPU or without, and how long it takes on a mobile network.
2. Safari does not drop the tab for its memory, with a long conversation open.
3. The keyboard comes up on a tap, does not hide the message box, and gives accents, autocorrect, predictive words, dictation and a Japanese keyboard.
4. A long press selects and copies.
5. VoiceOver: the order of the swipes, what the `application` role changes, rows out of view.
6. The notch and the home bar, turning the phone, the back swipe, text size.
7. The page comes back by itself after an hour out of sight.

## GPUI

Read, not tried: GPUI has a web target (one canvas, WebGPU with a WebGL2 fallback, from the documentation of its `gpui-pre-web` package); what was read of it says nothing of phones or screen readers.
