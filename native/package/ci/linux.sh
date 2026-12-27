#!/bin/sh
# The native app on Linux, from a clean container, in one command:
#
#   native/package/ci/linux.sh [results folder] [docker run options of the build]
#
# The build container checks, tests and packages what is in this folder (uncommitted changes included). A second one,
# with nothing that builds, installs the deb, draws the window on a virtual screen, has a session answered by the
# stand-in agent, then removes the package. Logs and pictures stay in the results folder (release/native-ci/linux).
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
results=${1:-$root/release/native-ci/linux}
[ $# -gt 0 ] && shift
mkdir -p "$results"
results=$(cd "$results" && pwd)
# the containers write there as their own user
chmod 777 "$results"
rm -f "$results"/*.log "$results"/*.png "$results"/*.deb "$results"/*.AppImage

docker build --target build -t snowkite-linux-build "$root/native/package/ci"
docker build --target bare -t snowkite-linux-bare "$root/native/package/ci"
docker run --rm --init --user snowkite -v "$root:/src:ro" -v "$results:/results" "$@" snowkite-linux-build sh /src/native/package/ci/linux-build.sh
docker run --rm --init -v "$root:/src:ro" -v "$results:/results" snowkite-linux-bare sh /src/native/package/ci/linux-installed.sh
echo "Linux: passed. Logs and pictures: $results"
