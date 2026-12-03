# Shared by the native verification runners after OUT is set.
mkdir -p "$OUT"
: > "$OUT/summary.txt"
verification_status=0
# Clear only this runner's report files, including when a prerequisite fails.
rm -f "$OUT"/{latency-trace,latency-no-trace,navigation-all,navigation-unprepared-2cpu,navigation-unprepared-1cpu}-report.json

step() {
  local name="$1" start=$SECONDS
  shift
  step_status=0
  "$@" > "$OUT/$name.txt" 2>&1 || step_status=$?
  printf '%s exit=%s seconds=%s\n' "$name" "$step_status" "$((SECONDS - start))" >> "$OUT/summary.txt"
  if (( step_status != 0 )); then
    verification_status=1
  fi
}

skip() {
  printf '%s skipped (%s)\n' "$1" "$2" >> "$OUT/summary.txt"
}

write_report() {
  local report="$1"
  shift
  "$@" --report "$report" || return
  if [ ! -s "$report" ]; then
    printf 'Missing report: %s\n' "$report" >&2
    return 1
  fi
}

step_report() {
  local name="$1"
  shift
  step "$name" write_report "$OUT/$name-report.json" "$@"
}

verify_latency() {
  local fixtures=unprepared-12mib,unprepared-line-101,unprepared-after-newline
  step_report latency-trace "$@" scripts/pty_interaction_latency.py --require-within-budget
  step_report latency-no-trace "$@" scripts/pty_interaction_latency.py --no-trace --require-within-budget
  step_report navigation-all "$@" scripts/pty_navigation.py --trace
  step_report navigation-unprepared-2cpu "$@" scripts/pty_navigation.py --trace --fixtures "$fixtures" --affinity 0,1
  step_report navigation-unprepared-1cpu "$@" scripts/pty_navigation.py --trace --fixtures "$fixtures" --affinity 0
}

finish() {
  cat "$OUT/summary.txt"
  exit "$verification_status"
}
