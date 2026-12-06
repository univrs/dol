#!/usr/bin/env bash
# Compile hello.dol to hello.wasm with this checkout's dol compiler (Track B:
# DOL straight to WASM, no Rust in between).
#   ./build.sh          compile and overwrite hello.wasm
#   ./build.sh --check  compile and fail if the result differs from the
#                       committed hello.wasm (drift check)
# tests/wasm_execution.rs (hello_dol_world) runs the same drift check.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=$(mktemp)
trap 'rm -f "$out"' EXIT

cargo run --quiet --manifest-path "$root/Cargo.toml" --features vudo --bin vudo -- \
  --quiet compile "$here/hello.dol" -o "$out"

if [ "${1:-}" = "--check" ]; then
  want=$(sha256sum "$here/hello.wasm" | cut -d' ' -f1)
  got=$(sha256sum "$out" | cut -d' ' -f1)
  echo "committed hello.wasm $want"
  echo "rebuilt   hello.wasm $got"
  [ "$want" = "$got" ] || { echo "hello.wasm drift: run ./build.sh and commit" >&2; exit 1; }
else
  cp "$out" "$here/hello.wasm"
  sha256sum "$here/hello.wasm"
fi
