#!/usr/bin/env bash
# Build cube.wasm reproducibly (README "Reproducible build").
#   ./build.sh          build and overwrite cube.wasm
#   ./build.sh --check  build and fail if the result differs from the
#                       committed cube.wasm (CI drift check)
set -euo pipefail
cd "$(dirname "$0")"
here=$(pwd)
worlds=$(cd ../.. && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}

# Toolchain comes from rust-toolchain.toml. Strip machine-specific paths
# from panic locations so the bytes do not depend on the checkout path.
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS="--remap-path-prefix=$worlds=/worlds --remap-path-prefix=$cargo_home=/cargo"
export CARGO_TARGET_DIR="$here/target"
export SOURCE_DATE_EPOCH=0

cargo build --release --locked --target wasm32-unknown-unknown -p cube-spirit
out="$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/cube_spirit.wasm"

if [ "${1:-}" = "--check" ]; then
  want=$(sha256sum cube.wasm | cut -d' ' -f1)
  got=$(sha256sum "$out" | cut -d' ' -f1)
  echo "committed cube.wasm $want"
  echo "rebuilt   cube.wasm $got"
  if [ "$want" != "$got" ]; then
    echo "cube.wasm drift: rebuild with ./build.sh and commit" >&2
    exit 1
  fi
else
  cp "$out" cube.wasm
  sha256sum cube.wasm
fi
