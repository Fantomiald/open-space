#!/bin/sh
# Builds snowkite-rune with Rune's headless tools, then runs it where it cannot reach the screen (macOS):
#
#   SNOWKITE_PAIR='<the pair link>' native/headless.sh --shot window.png --tree tree.json
set -eu
here=$(cd "$(dirname "$0")" && pwd)
"$here/preview.sh"
exec sandbox-exec -f "$here/no-window.sb" "${CARGO_TARGET_DIR:-$here/target}/preview/snowkite-rune" "$@"
