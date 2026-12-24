#!/usr/bin/env bash
# Compile commons.dol to commons.wasm, and its twin commons-free.wasm (the
# same world with everything between the norm markers cut out, so nothing
# is refused, owed or fined), with this checkout's dol compiler (Track B:
# DOL straight to WASM).
#   ./build.sh          compile and overwrite both .wasm files
#   ./build.sh --check  compile and fail if either differs from the
#                       committed file (drift check)
# tests/wasm_execution.rs (deontic_norms) runs the same drift check.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

sed '/^\/\/ ---- norms ----$/,/^\/\/ ---- end of norms ----$/d' \
  "$here/commons.dol" > "$tmp/commons-free.dol"
! grep -q '^norm ' "$tmp/commons-free.dol"

status=0
for name in commons commons-free; do
  src="$here/$name.dol"
  [ "$name" = commons-free ] && src="$tmp/commons-free.dol"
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
