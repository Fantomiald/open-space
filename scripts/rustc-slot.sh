#!/bin/sh
case " $* " in *' -vV '* | *' --print'*) exec "$@" ;; esac
slots=${SNOWKITE_COMPILERS:-$((($(getconf _NPROCESSORS_ONLN) + 1) / 2))}
folder=${SNOWKITE_COMPILER_SLOTS:-$HOME/Library/Caches/snowkite-compilers}
[ "$slots" -ge 1 ] 2>/dev/null && mkdir -p "$folder" && [ -w "$folder" ] || exec "$@"
while :; do
  slot=1
  while [ "$slot" -le "$slots" ]; do
    exec 9>>"$folder/$slot"
    taken=0
    /usr/bin/lockf -s -t 0 9 || taken=$?
    [ "$taken" -eq 75 ] || exec "$@"
    slot=$((slot + 1))
  done
  sleep 0.2
done
