# Sourced by the Linux scripts. `step <name> <command...>`: its output goes to /results/<name>.log, and a failure names
# the step and shows the end of that log. A function given to `step` chains its commands with &&: `set -e` is off in it.
step() {
  name=$1
  shift
  echo "== $name"
  if "$@" >"/results/$name.log" 2>&1; then
    return 0
  fi
  tail -n 60 "/results/$name.log"
  echo "FAILED at the step '$name' (the whole output: $name.log)"
  exit 1
}
