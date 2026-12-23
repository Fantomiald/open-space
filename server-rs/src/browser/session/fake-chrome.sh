#!/bin/sh
# The Chrome of the tests, run through a link in a folder of the test: the files beside the link say how it behaves.
root=$(dirname "$0")
if [ "$1" = "--version" ]; then echo "Google Chrome 158.0.0.1"; exit 0; fi
for arg; do case "$arg" in --user-data-dir=*) profile=${arg#--user-data-dir=};; esac; done
if [ -f "$root/exit" ]; then exit "$(cat "$root/exit")"; fi
if [ -f "$root/deaf" ]; then trap '' TERM; fi
printf '%s\n' "$*" >> "$root/launches"
echo $$ >> "$root/pids"
if [ ! -f "$root/silent" ]; then
  while [ -f "$root/hold" ]; do sleep 0.05; done
  cp "$root/port" "$profile/DevToolsActivePort"
fi
exec sleep 30
