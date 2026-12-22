#!/usr/bin/env bash
# Decides whether a finished workflow run should be rerun because GitHub never
# gave one of its jobs a runner (macOS arm64 capacity, "not acquired by Runner").
# Usage: runner-retry.sh <jobs.json> <annotations dir>
#   jobs.json: GET /repos/{repo}/actions/runs/{id}/attempts/{n}/jobs
#   <dir>/<job id>.json: GET /repos/{repo}/check-runs/{job id}/annotations
# Prints "rerun: <jobs>" only when every failed or cancelled job lost its
# runner; otherwise "skip: <reason>". A real failure is never retried.
set -euo pipefail
jobs=$1 ann=$2
lost='was not acquired by Runner'
failed=$(jq -r '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled" or .conclusion == "timed_out") | .id' "$jobs")
if [ -z "$failed" ]; then echo "skip: nothing failed"; exit 0; fi
names=()
for id in $failed; do
  name=$(jq -r --argjson id "$id" '.jobs[] | select(.id == $id) | .name' "$jobs")
  if [ -f "$ann/$id.json" ] && jq -e --arg m "$lost" 'any(.[]; .message | contains($m))' "$ann/$id.json" > /dev/null; then
    names+=("$name")
  else
    echo "skip: '$name' did not lose its runner"; exit 0
  fi
done
printf 'rerun: %s\n' "$(IFS=,; echo "${names[*]}")"
