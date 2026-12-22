#!/bin/sh
# Builds the Rune window for a browser, in a container: nothing is installed on this computer.
#
#   prototype/web/build.sh [options of Rune's scripts/web-build.sh, such as --size or --opt]
#
# The page is written to prototype/web/dist (or prototype/web/$OUT). Downloads and compiled crates are kept in the
# Docker volumes atrium-rune-web-*; `docker volume rm` them to start from nothing.
set -eu
web=$(cd "$(dirname "$0")" && pwd)
out="$web/${OUT:-dist}"
mkdir -p "$out"

docker run --rm --init \
  -v "$web/..:/prototype:ro" \
  -v "$out:/out" \
  -v atrium-rune-web-registry:/usr/local/cargo/registry \
  -v atrium-rune-web-git:/usr/local/cargo/git \
  -v atrium-rune-web-target:/target \
  -v atrium-rune-web-tools:/tools \
  -e CARGO_TARGET_DIR=/target \
  rust:1.99-bookworm bash -euc '
    export PATH=/tools/bin:$PATH
    rustup target add wasm32-unknown-unknown
    cd /prototype/rune
    cargo fetch --locked
    # the command line tool and the library in the page must be of one version
    bindgen=$(sed -n "/^name = \"wasm-bindgen\"$/{n;s/^version = \"\(.*\)\"$/\1/p;}" Cargo.lock)
    [ "$(wasm-bindgen --version 2>/dev/null)" = "wasm-bindgen $bindgen" ] || cargo install wasm-bindgen-cli --version "$bindgen" --locked --root /tools --force
    # not the wasm-opt of Debian: it is from 2022, and what it wrote did not load. Built from source, once.
    case " $* " in
      *" --opt "* | *" --size "*) wasm-opt --version 2>/dev/null | grep -q "^wasm-opt version 116 " || cargo install wasm-opt --version 0.116.1 --locked --root /tools --force ;;
    esac
    rev=$(sed -n "s/^rune = .*rev = \"\(.\{7\}\).*/\1/p" Cargo.toml)
    build=$(echo /usr/local/cargo/git/checkouts/rune-*/"$rev"/scripts/web-build.sh)
    # no jspi: Safari and Firefox do not have it
    bash "$build" atrium-rune --no-default-features --out /out "$@"
  ' build "$@"
