#!/bin/sh
# Stands in for the Tailscale CLI, under a name of each test's own: what it is asked is appended to <name>.asked, what it
# answers to a command is in <name>.<command>; without one it fails, and with <name>.hang it says that and never ends.
echo "$*" >> "$0.asked"
[ -f "$0.hang" ] && cat "$0.hang" >&2 && exec sleep 600
[ -f "$0.$1" ] && exec cat "$0.$1"
echo "$1 refused" >&2
exit 1
