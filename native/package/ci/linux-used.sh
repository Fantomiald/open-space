# The installed app as a user has it, on a virtual screen and made up data: the window drawn, a message sent to a
# session and answered by the stand-in agent, quit with its server, what it remembers still there at the next start.
set -eu

fail() {
  echo "FAILED: $*"
  import -window root /results/linux-failed.png 2>/dev/null || true
  tail -n 30 "$OFFICE_DIR/server.log" 2>/dev/null || true
  xwininfo -root -tree 2>/dev/null | grep -i snowkite || echo "no window bears the app's name"
  exit 1
}

# wait_for <seconds> <what> <command...>: the command tried until it succeeds
wait_for() {
  left=$(($1 * 5))
  what=$2
  shift 2
  until "$@" >/dev/null 2>&1; do
    left=$((left - 1))
    [ "$left" -gt 0 ] || fail "not after the wait: $what"
    sleep 0.2
  done
}

# no Node is in the package, nor on the PATH of the app: this one only drives the check
node=/opt/tools/node

listens() {
  "$node" -e "require('net').connect(4848, '127.0.0.1').on('connect', () => process.exit(0)).on('error', () => process.exit(1))"
}

gone() {
  ! kill -0 "$app" 2>/dev/null && ! pgrep -f resources/snowkite-server && ! listens
}

packaged=$(find /opt/Snowkite \( -name node -o -name node.exe -o -name electron \) -type f)
[ -z "$packaged" ] || fail "the package holds $packaged"
! command -v node >/dev/null || fail "there is a Node on the PATH: nothing would show that the app needs none"

data=$(mktemp -d)
"$node" --input-type=module -e "import { seed } from '/src/scripts/bench/seed.ts'; seed('$data', 130);"
export HOME="$data/home" OFFICE_DIR="$data/office" OFFICE_ROOTS="$data/work" XDG_CONFIG_HOME="$data/home/.config"
# as a desktop session gives it
export XDG_RUNTIME_DIR="$data/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR"
# the stand-in agent is a script of Node: started by the full name of the one that drives the check
printf '#!/bin/sh\nexec %s /src/scripts/bench/fake-claude.ts "$@"\n' "$node" >"$data/claude"
chmod +x "$data/claude"
export CLAUDE_BIN="$data/claude" DISPLAY=:99
# a fixed place, so that the clicks below fall where they are meant: the app reads it because it is installed
mkdir -p "$XDG_CONFIG_HOME/Snowkite"
echo '{"x":0,"y":0,"width":1400,"height":860,"maximized":false}' >"$XDG_CONFIG_HOME/Snowkite/window.json"

Xvfb :99 -screen 0 1440x900x24 -nolisten tcp >/results/xvfb.log 2>&1 &
wait_for 20 "the virtual screen" xdpyinfo
openbox >/results/openbox.log 2>&1 &
# a window mapped while the window manager is still starting can be left unmapped
managed() {
  xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"
}
wait_for 20 "the window manager" managed

start() {
  snowkite >"/results/$1.log" 2>&1 &
  app=$!
  wait_for 60 "the server of the app" listens
  pgrep -f resources/snowkite-server >/dev/null || fail "what listens is not the server of the package"
  from=$(date +%s)
  wait_for 120 "the window" xdotool search --onlyvisible --class snowkite
  echo "$1: the window is there $(($(date +%s) - from)) s after its server"
  # the sessions arrive and are drawn
  sleep 5
  kill -0 "$app" || fail "the app stopped by itself: $(tail -n 5 "/results/$1.log")"
  import -window root "/results/$1.png"
}

quit() {
  kill -TERM "$app"
  wait_for 30 "the app and its server gone" gone
}

sent() {
  log=$(grep -l "hello from the package" "$OFFICE_DIR"/logs/*.jsonl)
  grep -q "### Step" "$log"
}

size() {
  xdotool search --onlyvisible --class snowkite getwindowgeometry --shell | grep -E "^(WIDTH|HEIGHT)="
}

# frame_button <pixels from the right edge>: a button of the frame openbox draws, clicked
frame_button() {
  id=$(xdotool search --onlyvisible --class snowkite | head -n 1)
  xwininfo -id "$id" >"$data/window"
  left=$(awk '/Absolute upper-left X/ { print $NF }' "$data/window")
  top=$(awk '/Absolute upper-left Y/ { print $NF }' "$data/window")
  width=$(awk '/Width:/ { print $NF }' "$data/window")
  xdotool mousemove $((left + width - $1)) $((top - 10)) click 1
}

maximized() {
  xprop -id "$(xdotool search --onlyvisible --class snowkite | head -n 1)" _NET_WM_STATE | grep -q MAXIMIZED_VERT
}

not_maximized() {
  ! maximized
}

# the app runs without a window: a second start gives it back
open_again() {
  timeout 20 snowkite >>/results/linux-open-again.log 2>&1 || true
  wait_for 10 "the window opened again" xdotool search --onlyvisible --class snowkite
}

closed() {
  ! xdotool search --onlyvisible --class snowkite
}

# kept <true|false>: the size of the window when it is not maximized, and whether it is, saved for the next start
kept() {
  "$node" -e "
    const { width, height, maximized } = JSON.parse(require('fs').readFileSync('$XDG_CONFIG_HOME/Snowkite/window.json', 'utf8'));
    process.exit('WIDTH=' + width + ' HEIGHT=' + height + ' ' + maximized === '$(echo $first) $1' ? 0 : 1)"
}

# kept_after <what> <true|false>
kept_after() {
  kept "$2" || fail "after $1, not kept as $(echo $first) maximized=$2: $(cat "$XDG_CONFIG_HOME/Snowkite/window.json")"
}

start linux-window
first=$(size)
# "What's new" opens over the sessions at the first start of a version, once
xdotool key Escape
sleep 1
# the message box of the session shown first: at a fixed height above the foot of the window, whose size varies
eval "$(xdotool search --onlyvisible --class snowkite getwindowgeometry --shell)"
# relative to the window: the place getwindowgeometry gives counts the frame twice under openbox
xdotool mousemove --window "$WINDOW" 600 $((HEIGHT - 138)) click 1
sleep 0.5
xdotool type --delay 50 "hello from the package"
xdotool key Return
wait_for 40 "the stand-in agent's answer in the session" sent
sleep 3
import -window root /results/linux-session.png
quit

[ -f "$XDG_CONFIG_HOME/Snowkite/preferences.json" ] || fail "nothing was remembered in $XDG_CONFIG_HOME/Snowkite"
start linux-again
again=$(size)
[ "$again" = "$first" ] || fail "the window came back at another size:" $again "instead of" $first
# maximized, then closed by its button: the app runs on without a window
frame_button 32
wait_for 10 "the window maximized" maximized
wait_for 10 "the maximized window saved" kept true
frame_button 10
wait_for 10 "the window closed" closed
sleep 2
kept_after "closing the maximized window" true
open_again
wait_for 10 "the window opened again maximized" maximized
sleep 3
kept_after "opening the maximized window again" true
frame_button 32
wait_for 10 "the window opened again no longer maximized" not_maximized
sleep 1
again=$(size)
[ "$again" = "$first" ] || fail "opened again and no longer maximized, the window has another size:" $again "instead of" $first
kept_after "making it small right after it was opened again" false
frame_button 10
wait_for 10 "the small window closed" closed
open_again
sleep 3
not_maximized || fail "a window closed small came back maximized"
kept_after "opening the small window again" false
frame_button 32
wait_for 10 "the window maximized again" maximized
wait_for 10 "the window maximized again saved" kept true
frame_button 10
wait_for 10 "the window closed again" closed
quit
kept_after "quitting without a window" true

start linux-maximized
maximized || fail "the window did not come back maximized"
quit
kept_after "quitting with the window maximized" true

start linux-unmaximized
maximized || fail "the window did not come back maximized the second time"
frame_button 32
wait_for 10 "the window no longer maximized" not_maximized
sleep 2
again=$(size)
[ "$again" = "$first" ] || fail "no longer maximized, the window has another size:" $again "instead of" $first
quit
kept_after "quitting once no longer maximized" false

# the AppImage, without FUSE as a container has none
cp /results/*.AppImage "$data/Snowkite.AppImage"
chmod +x "$data/Snowkite.AppImage"
setsid "$data/Snowkite.AppImage" --appimage-extract-and-run >/results/appimage.log 2>&1 &
app=$!
wait_for 90 "the server of the AppImage" listens
sleep 5
kill -0 "$app" || fail "the AppImage stopped by itself"
import -window root /results/linux-appimage.png
# the program is a child of the AppImage's own starter: all of its group is asked to end, as at the end of a session
kill -TERM "-$app"
wait_for 30 "the AppImage and its server gone" gone
echo "used: window drawn, a session answered, quit, started again, AppImage started"
