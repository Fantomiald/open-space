# The installed app as a user has it, on a virtual screen and made up data: the window drawn, a message sent to a
# session and answered by the stand-in agent, quit with its server, what it remembers still there at the next start.
set -eu

fail() {
  echo "FAILED: $*"
  import -window root /results/linux-failed.png 2>/dev/null || true
  tail -n 30 "$OFFICE_DIR/server.log" 2>/dev/null || true
  xwininfo -root -tree 2>/dev/null | grep -i atrium || echo "no window bears the app's name"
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

listens() {
  /opt/Atrium/resources/node -e "require('net').connect(4848, '127.0.0.1').on('connect', () => process.exit(0)).on('error', () => process.exit(1))"
}

gone() {
  ! kill -0 "$app" 2>/dev/null && ! pgrep -f resources/app/server && ! listens
}

data=$(mktemp -d)
/opt/Atrium/resources/node --input-type=module -e "import { seed } from '/src/scripts/bench/seed.ts'; seed('$data', 130);"
export HOME="$data/home" OFFICE_DIR="$data/office" OFFICE_ROOTS="$data/work" XDG_CONFIG_HOME="$data/home/.config"
# as a desktop session gives it
export XDG_RUNTIME_DIR="$data/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR"
export CLAUDE_BIN=/src/scripts/bench/fake-claude.ts PATH="/opt/Atrium/resources:$PATH" DISPLAY=:99
# a fixed place, so that the clicks below fall where they are meant: the app reads it because it is installed
mkdir -p "$XDG_CONFIG_HOME/Atrium"
echo '{"x":0,"y":0,"width":1400,"height":860,"maximized":false}' >"$XDG_CONFIG_HOME/Atrium/window.json"

Xvfb :99 -screen 0 1440x900x24 -nolisten tcp >/results/xvfb.log 2>&1 &
wait_for 20 "the virtual screen" xdpyinfo
openbox >/results/openbox.log 2>&1 &
# a window mapped while the window manager is still starting can be left unmapped
managed() {
  xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"
}
wait_for 20 "the window manager" managed

start() {
  atrium >"/results/$1.log" 2>&1 &
  app=$!
  wait_for 60 "the server of the app" listens
  from=$(date +%s)
  wait_for 120 "the window" xdotool search --onlyvisible --class atrium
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
  xdotool search --onlyvisible --class atrium getwindowgeometry --shell | grep -E "^(WIDTH|HEIGHT)="
}

start linux-window
first=$(size)
# "What's new" opens over the sessions at the first start of a version, once
xdotool key Escape
sleep 1
# the message box of the session shown first: at a fixed height above the foot of the window, whose size varies
eval "$(xdotool search --onlyvisible --class atrium getwindowgeometry --shell)"
# relative to the window: the place getwindowgeometry gives counts the frame twice under openbox
xdotool mousemove --window "$WINDOW" 600 $((HEIGHT - 138)) click 1
sleep 0.5
xdotool type --delay 50 "hello from the package"
xdotool key Return
wait_for 40 "the stand-in agent's answer in the session" sent
sleep 3
import -window root /results/linux-session.png
quit

[ -f "$XDG_CONFIG_HOME/Atrium/preferences.json" ] || fail "nothing was remembered in $XDG_CONFIG_HOME/Atrium"
start linux-again
again=$(size)
[ "$again" = "$first" ] || fail "the window came back at another size:" $again "instead of" $first
quit

# the AppImage, without FUSE as a container has none
cp /results/*.AppImage "$data/Atrium.AppImage"
chmod +x "$data/Atrium.AppImage"
setsid "$data/Atrium.AppImage" --appimage-extract-and-run >/results/appimage.log 2>&1 &
app=$!
wait_for 90 "the server of the AppImage" listens
sleep 5
kill -0 "$app" || fail "the AppImage stopped by itself"
import -window root /results/linux-appimage.png
# the program is a child of the AppImage's own starter: all of its group is asked to end, as at the end of a session
kill -TERM "-$app"
wait_for 30 "the AppImage and its server gone" gone
echo "used: window drawn, a session answered, quit, started again, AppImage started"
