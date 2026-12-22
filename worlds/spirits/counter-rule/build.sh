#!/usr/bin/env bash
# Compile counter.dol to counter.wasm, and its twin counter-ok.wasm (the same
# world with GLITCH_TICK = 0, so no rule ever breaks), with this checkout's
# dol compiler (Track B: DOL straight to WASM).
#   ./build.sh          compile and overwrite both .wasm files
#   ./build.sh --check  compile and fail if either differs from the
#                       committed file (drift check)
# tests/rules_run.rs (counter_rule_world) runs the same drift check.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

sed 's/^sex var GLITCH_TICK: i64 = 7$/sex var GLITCH_TICK: i64 = 0/' \
  "$here/counter.dol" > "$tmp/counter-ok.dol"
grep -q '^sex var GLITCH_TICK: i64 = 0$' "$tmp/counter-ok.dol"

status=0
for name in counter counter-ok; do
  src="$here/$name.dol"
  [ "$name" = counter-ok ] && src="$tmp/counter-ok.dol"
  cargo run --quiet --manifest-path "$root/Cargo.toml" --features vudo --bin dol -- \
    --quiet compile "$src" -o "$tmp/$name.wasm"
  if [ "${1:-}" = "--check" ]; then
    want=$(sha256sum "$here/$name.wasm" | cut -d' ' -f1)
    got=$(sha256sum "$tmp/$name.wasm" | cut -d' ' -f1)
    echo "committed $name.wasm $want"
    echo "rebuilt   $name.wasm $got"
    [ "$want" = "$got" ] || { echo "$name.wasm drift: run ./build.sh and commit" >&2; status=1; }
  else
    cp "$tmp/$name.wasm" "$here/$name.wasm"
    sha256sum "$here/$name.wasm"
  fi
done
exit $status
