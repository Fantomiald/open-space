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

if [ "$(uname)" = Darwin ] && [ -d "$target/preview" ] && [ "$(du -skx "$target/preview" | cut -f1)" -gt 15728640 ] && ! lsof -t "$target"/preview/.cargo*lock >/dev/null 2>&1; then
  echo "the preview build was too big, it starts afresh" >&2
  rm -rf "$target/preview"
fi
if [ "$(uname)" = Darwin ] && [ ! -d "$target/preview" ]; then
  from=$shared
  if [ ! -d "$from" ]; then
    from=$(git -C "$here" worktree list --porcelain | sed -n 's/^worktree //p' | while IFS= read -r other; do
      if [ -d "$other/native/target/preview" ]; then echo "$other/native/target/preview"; break; fi
    done)
  fi
  if [ -n "$from" ] && clone "$from" "$target/preview"; then
    echo "starting from the build in $from" >&2
    [ -f "$target/CACHEDIR.TAG" ] || echo "Signature: 8a477f597d28d172789f06886806bc55" > "$target/CACHEDIR.TAG"
    find "$here/app" "$here/core" -name '*.rs' -exec touch {} +
  fi
fi
cores=$(getconf _NPROCESSORS_ONLN)
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$(((cores + 1) / 2))}"
[ "$(uname)" != Darwin ] || [ -n "${CI:-}" ] || export RUSTC_WRAPPER="${RUSTC_WRAPPER:-$here/../scripts/rustc-slot.sh}"
if [ "${1:-}" = test ]; then
  shift
  exec nice -n 10 cargo test --config "$here/.cargo/config.toml" --profile preview --features tooling --locked --manifest-path "$here/Cargo.toml" -p snowkite-rune --lib -- "$@"
fi
# without them a release build ignores the headless flags and opens a real window
nice -n 10 cargo build --profile preview -p snowkite-rune --features tooling --manifest-path "$here/Cargo.toml"
if [ "$(uname)" = Darwin ] && [ ! -d "$shared" ] && clone "$target/preview" "$shared"; then
  find "$(dirname "$shared")" -mindepth 1 -maxdepth 1 -type d ! -name "$key*" ! -name '*.*' -exec rm -rf {} +
fi
