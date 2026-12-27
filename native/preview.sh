#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$here/target}
key=$( (rustc -vV; cat "$here/Cargo.lock" "$here/Cargo.toml") | shasum | cut -c1-12)
shared=${SNOWKITE_PREVIEW_CACHE:-$HOME/Library/Caches/snowkite-preview}/$key

clone() {
  mkdir -p "$(dirname "$2")"
  cp -cRp "$1" "$2.$$" && mv "$2.$$" "$2"
}

if [ "$(uname)" = Darwin ] && [ ! -d "$target/preview" ]; then
  from=$shared
  if [ ! -d "$from" ]; then
    from=$(git -C "$here" worktree list --porcelain | sed -n 's/^worktree //p' | while IFS= read -r other; do
      if [ -d "$other/native/target/preview" ]; then echo "$other/native/target/preview"; break; fi
    done)
  fi
  if [ -n "$from" ] && clone "$from" "$target/preview"; then
    echo "starting from the build in $from" >&2
    find "$here/app" "$here/core" -name '*.rs' -exec touch {} +
  fi
fi
cores=$(getconf _NPROCESSORS_ONLN)
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$(((cores + 1) / 2))}"
if [ "${1:-}" = test ]; then
  shift
  exec nice -n 10 cargo test --config "$here/.cargo/config.toml" --profile preview --features tooling --locked --manifest-path "$here/Cargo.toml" -p snowkite-rune --lib -- "$@"
fi
# without them a release build ignores the headless flags and opens a real window
nice -n 10 cargo build --profile preview -p snowkite-rune --features tooling --manifest-path "$here/Cargo.toml"
if [ "$(uname)" = Darwin ] && [ ! -d "$shared" ]; then clone "$target/preview" "$shared" || true; fi
