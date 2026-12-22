#!/usr/bin/env bash
# Tests for runner-retry.sh, run offline: the run's jobs and each job's
# annotations are written to files instead of read from the GitHub API.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
fail=0
NOT_ACQUIRED='The job was not acquired by Runner of type hosted even after multiple attempts'
CAPACITY='Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.'
job() { # job <id> <name> <conclusion> <annotation messages...>
  local id=$1 name=$2 conclusion=$3; shift 3
  printf '{"id":%s,"name":"%s","conclusion":"%s"}\n' "$id" "$name" "$conclusion" >> "$t/jobs.jsonl"
  printf '%s\n' "$@" | jq -R 'select(length>0)|{message:.}' | jq -s . > "$t/ann/$id.json"
}
reset() { rm -rf "$t/ann" "$t/jobs.jsonl"; mkdir -p "$t/ann"; }
expect() { # expect <rerun|skip> <name>
  local want=$1 name=$2
  jq -s '{jobs:.}' "$t/jobs.jsonl" > "$t/jobs.json"
  got=$("$here/runner-retry.sh" "$t/jobs.json" "$t/ann" 2> "$t/err" | head -1 | cut -d: -f1)
  if [ "$got" = "$want" ]; then echo "ok   $name"; else echo "FAIL $name (wanted $want, got '$got')"; sed 's/^/     /' "$t/err"; fail=1; fi
}

reset
job 1 "Test (ubuntu-latest, stable)" success
job 2 "Test (macos-latest, stable)" cancelled "$NOT_ACQUIRED" "$CAPACITY"
expect rerun "a macOS job GitHub never gave a runner"

reset
job 2 "Test (macos-latest, stable)" cancelled "$NOT_ACQUIRED"
job 3 "WASM Tests (macos-latest)" cancelled "$NOT_ACQUIRED"
expect rerun "two jobs that never got a runner"

reset
job 2 "Test (macos-latest, stable)" cancelled "$NOT_ACQUIRED"
job 4 "Test (ubuntu-latest, stable)" failure "Process completed with exit code 101."
expect skip "a real test failure is never retried, even beside an unacquired job"

reset
job 2 "Test (macos-latest, stable)" cancelled
expect skip "a job cancelled by a newer push or by hand"

reset
job 5 "Tauri Build (macOS)" cancelled "$CAPACITY"
expect skip "the capacity notice alone is not a lost runner"

reset
job 1 "Test (ubuntu-latest, stable)" success
job 6 "Code Coverage" skipped
expect skip "a run with nothing failed"

exit $fail
