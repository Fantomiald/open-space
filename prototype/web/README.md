# The Rune window in a phone browser (prototype)

The program of [prototype/rune](../rune) built for the web. On a screen narrower than 700 px it shows one thing at a time: the list of sessions, then one conversation and its message box. The address names the conversation read (`#session=`), so the phone's back, a reload and a link work as on the React page. What it took and how it compares with the React page is in [notes/phone.md](../notes/phone.md).

## Build

Docker is all it needs: nothing is installed on the computer. From the root of the repository:

```sh
prototype/web/build.sh                             # into prototype/web/dist
OUT=dist-size prototype/web/build.sh --size        # smaller, slower to build
OUT=dist-opt prototype/web/build.sh --opt          # the default build through wasm-opt
```

The first build downloads and compiles Rune (a few minutes). What it keeps is in the Docker volumes `atrium-rune-web-registry`, `-git`, `-target` and `-tools`; `docker volume rm` removes them.

## Serve

Against a throwaway Atrium, never the one you work in (port 4848 is refused):

```sh
npm ci && npm run build
node prototype/gpui/bench/serve.ts 200             # prints a pair link; Ctrl+C removes everything
ATRIUM_PAIR='<the pair link>' node prototype/web/serve.ts            # prints the link to open
```

`serve.ts <folder> <port>` serves another folder or port (`dist`, the React page, can be served the same way). It listens on `127.0.0.1` only and adds no right of its own: the browser pairs with the secret of the link, and only the page it served may open the WebSocket. It is not made to be reached from a phone.

## Measure

Both pages at a phone's size in a headless Chrome with touch, with the Atrium, the data and the servers it needs. Nothing opens on the screen. macOS, with Google Chrome:

```sh
npm ci && npm run build && prototype/web/build.sh
node prototype/web/measure.ts                      # figures, trees and pictures in prototype/web/results
```

The bench's own tests and types:

```sh
node --test prototype/web/serve.test.ts
npx tsc --noEmit -p prototype/web
```
