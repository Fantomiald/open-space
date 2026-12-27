# Upkeep of Rune and GPUI: changes, old versions, authors, licences, open reports

State of 22 December 2026. "Two months" is from 22 October 2026, which is also the day Rune's repository starts.
Rune is taken at `24276e4` on `dev` (the app now pins the revision in `native/app/Cargo.toml`). GPUI is 0.3.0 with GPUI Kit, the libraries of the GPUI window that was tried (not in this tree).

## In short

| | Rune | GPUI with GPUI Kit |
| --- | --- | --- |
| Releases | none: you pin a commit of `dev` | crates on crates.io, 9 GPUI Kit releases in two months |
| Marked breaking changes, two months | 10 commits, 11 changelog entries | 25 items in release notes |
| Crates built, bare app, all systems | 78 | 801 |
| Crates built, bare app, macOS | 50 | 471 |
| Own code to take over | 56 crates, about 2.2 million lines | 36 crates, about 0.76 million lines |
| Licences to name | OFL-1.1 (fonts) | MPL-2.0 (three crates), NCSA (one crate) |

## Breaking changes

The two projects do not mark them the same way, so the counts are not comparable one to one. Both are what the
project itself calls breaking; neither counts a break nobody marked.

**Rune: 10 commits with `!`, 11 changelog entries.** All 10 commits are dated 9 December: the mark is not used
before that day in the two months, so the count is a floor. The changelog only lists changes that move what an
application draws or does, under one heading, `dev`: it has 2,530 entries.

```sh
git clone https://github.com/anomalyco/rune && cd rune && git checkout 24276e44
git log --since=2026-10-22 --format=%s | grep -cE '^[a-z]+(\([^)]*\))?!:'          # 10
grep -ciE '\*\*breaking|breaking:|breaking change|\(breaking' CHANGELOG.md        # 11
```

**GPUI Kit: 25 items** (top lines under "Breaking Changes") in the 9 releases from 0.8.1 to 1.1.0:
0.9.0: 3 lines for one change, 0.10.0: 3, 0.11.0: 3, 0.12.0: 5, 0.13.0: 4, 1.0.0: 7, the others none.

```sh
for t in v0.8.1 v0.9.0 v0.9.1 v0.10.0 v0.11.0 v0.12.0 v0.13.0 v1.0.0 v1.1.0; do
  printf '%s ' $t
  gh release view $t -R longbridge/gpui-kit --json body -q .body |
    awk '/^## /{f=($0 ~ /^## Breaking [Cc]hanges/);next} f && /^(- |\*\*)/' | wc -l
done
```

From [1.0.0](https://github.com/longbridge/gpui-kit/releases/tag/v1.0.0) the Kit promises no breaking change to its own
API in 1.x. The promise leaves out GPUI: an upgrade of GPUI, which can change the API the Kit hands on, may come in a
minor release, with its changes listed. [1.1.0](https://github.com/longbridge/gpui-kit/releases/tag/v1.1.0), one week
later, says it breaks nothing.

GPUI itself, under the Kit, is before 1.0. Its crates were published
[0.2.2 on 22 October 2025 and then 0.3.0 on 9 December 2026](https://crates.io/crates/gpui/versions).

## An old pinned version

**Tried** on macOS with Homebrew's Rust 1.100.1. Nothing was run, only built or checked.

**Rune, the oldest commit of `dev`** ([484b766](https://github.com/anomalyco/rune/commit/484b76675f), 22 October):
the `settings` example builds as it is, with the committed `Cargo.lock`. So the oldest revision that builds is the
first one. This is one example on one system, not every crate. A pin keeps working, and gets no fix: there is no
release to take one from, a fix means moving to a later commit with everything between.

```sh
git checkout 484b76675f && cargo build -p settings
```

**GPUI Kit 1.0.0**, a small application with one button:

- `gpui-kit = "=1.0.0"` alone does **not** hold the Kit at 1.0.0: a new resolution takes `gpui-base`,
  `gpui-component` and `gpui-kit-assets` 1.1.0 under it. It checks.
- With the three brought back to 1.0.0 (component and assets first, then base) it checks too. Only `Cargo.lock`
  keeps them there.

```sh
cargo generate-lockfile
cargo update -p gpui-component --precise 1.0.0
cargo update -p gpui-kit-assets --precise 1.0.0
cargo update -p gpui-base --precise 1.0.0
cargo check
```

## Who writes each project

Commits since 22 October, by the author name in git, which may split one person in two.

```sh
git log --since=2026-10-22 --format=%an | wc -l
git shortlog -sn --since=2026-10-22 HEAD
```

| Project | Commits | Author names | Most of it |
| --- | --- | --- | --- |
| [Rune](https://github.com/anomalyco/rune) (Anomaly, the OpenCode team) | 9,869 | 19 | Luke Parker 7,385 and Kit Langton 2,065: 96 % |
| [GPUI Kit](https://github.com/longbridge/gpui-kit) (Longbridge) | 1,037 | 184 | three names, 179, 172 and 86: 42 % |
| [GPUI](https://github.com/zed-industries/gpui) (Zed Industries) | 525 | 114 | Lukas Wirth 270: 51 % |

`gpui-fast`, the second engine GPUI Kit can use, is a separate Longbridge repository, not counted.

## If it stops

All three are open source (MIT for Rune, Apache-2.0 for GPUI and GPUI Kit), so a fork is allowed. The question is
its size. Lines of Rust under `src/` of the project's own crates in a bare application's dependency tree, test files
left out, tests written inside other files counted:

| | Own crates | Lines | Third party crates |
| --- | --- | --- | --- |
| Rune | 56 | 2,191,032 | 22 |
| GPUI and GPUI Kit | 36 | 756,454 | 765 |

- **Rune** writes almost everything itself: windows, GPU backends, text, SVG, spell checking, updates. Little comes
  from outside, so little can break from outside, and a fork is a very large codebase that two people mostly wrote.
  A pinned commit would keep building, as the first one still does.
- **GPUI** is smaller to take over and rests on many crates that others keep. A stop of GPUI Kit alone leaves GPUI,
  with a smaller set of components. A stop of GPUI leaves the Kit on 0.3.0.

## Licences

Every crate of the normal and build dependencies (not the test ones), all systems. `cargo deny` and `cargo license`
were not installed; the licence of each crate is the same field they read, taken from `cargo metadata`.

The bare applications are one `main` and one line of dependencies: `rune` at `24276e4` with default features, and
`gpui-kit = "=1.1.0"`. Save this as `licences.py` and run `cargo metadata --format-version 1 | python3 -I licences.py`
in each:

```python
import json, sys, collections
m = json.load(sys.stdin)
pkg = {p['id']: p for p in m['packages']}
node = {n['id']: n for n in m['resolve']['nodes']}
seen, todo = set(), [m['resolve']['root']]
while todo:
    for d in node[todo.pop()]['deps']:
        if d['pkg'] not in seen and any(k['kind'] != 'dev' for k in d['dep_kinds']):
            seen.add(d['pkg'])
            todo.append(d['pkg'])
print(len(seen), 'crates')
for licence, n in collections.Counter(str(pkg[i]['license']) for i in seen).most_common():
    print(n, licence)
```

**Rune, 78 crates:** 56 MIT, 16 MIT OR Apache-2.0, and one each of six other expressions. All are MIT, Apache, BSD,
Zlib or Unicode except:

- `rune-text-fonts`: MIT AND **OFL-1.1**, for the fonts it embeds.

`rune-svg` is MIT AND BSD-3-Clause. Rune's
[third party notices](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/THIRD_PARTY_NOTICES.md)
list code and data a crate list does not show (math fonts, cursor pictures from Chromium, Win32 bindings): they have
to be carried with an application that uses them.

**GPUI Kit, 801 crates:** mostly MIT and Apache-2.0, then Zlib, Unicode-3.0, Unlicense, BSD, ISC, BSL-1.0, CC0 and
0BSD, all permissive. Not in that family:

| Crate | Licence | Where it comes in |
| --- | --- | --- |
| `option-ext` | **MPL-2.0** | under `dirs`, all desktop systems |
| `cbindgen` (two versions) | **MPL-2.0** | a build tool, in the macOS tree; not in the program |
| `dwrote` | **MPL-2.0** | DirectWrite binding under `zed-font-kit`; in the all systems tree only |
| `libfuzzer-sys` | (MIT OR Apache-2.0) AND **NCSA** | in the all systems tree only |

MPL-2.0 asks that changes to its own files be published, not the application's. No GPL or LGPL applies: where they
appear it is as one choice beside a permissive one.

Snowkite's own window adds web views through `wry`, which brings MPL-2.0 crates too (see `native/NOTICES.md`); the Rune counts above are for a bare application.

The GPUI window's own tree is larger (949 crates, 548 on macOS) because it adds a web view: that brings four more
MPL-2.0 crates through `wry` (`cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`), not in the macOS tree.

The npm side of Snowkite (the server and the page) is not looked at here.

## Open reports that touch us

Open on 22 December, found by searching titles (tray, always on top, notification, accessibility, IME, selection,
memory, webview, updater). This is what a title search shows, not a review of every report. Open reports in all:
Rune 202, GPUI Kit 39, GPUI 254.

| Report | What it is for Snowkite |
| --- | --- |
| [rune#11497](https://github.com/anomalyco/rune/issues/11497) | GNOME Wayland: no always on top, no window on every desktop (the windows taken out) |
| [rune#11303](https://github.com/anomalyco/rune/issues/11303) | Linux tray: a menu click cannot bring the window forward |
| [rune#11509](https://github.com/anomalyco/rune/issues/11509) | Wayland: accents and input methods in custom text still to be verified |
| [rune#11055](https://github.com/anomalyco/rune/issues/11055) | Markdown: a partial selection does not give its place in the source |
| [gpui#679](https://github.com/zed-industries/gpui/issues/679) | tracking report: screen reader support is not complete |
| [gpui#274](https://github.com/zed-industries/gpui/issues/274) | text fields do not expose their value and selection to screen readers |
| [gpui#218](https://github.com/zed-industries/gpui/issues/218) | Windows: an input method composition cannot be cancelled when a field loses focus |
| [gpui#124](https://github.com/zed-industries/gpui/issues/124) | X11: input methods stop working after an error |
| [gpui#932](https://github.com/zed-industries/gpui/issues/932) | Macs with two GPUs: severe slowness from the wrong device |
| [gpui#515](https://github.com/zed-industries/gpui/issues/515) | Windows: threads, handles and memory leak each time an application object is made |
| [gpui-kit#4181](https://github.com/longbridge/gpui-kit/issues/4181) | Windows: an input method composition is not ended on blur |
| [gpui-kit#3295](https://github.com/longbridge/gpui-kit/issues/3295) | a crash when revealing a range in a virtual list |

The three reports Rune's Electron guide names for its gaps (#5273, #412, #6142) are closed.
