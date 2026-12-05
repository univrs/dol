#!/usr/bin/env bash
# Build a world Spirit's .wasm reproducibly (runtime README, "Reproducible
# build"). Each Spirit's build.sh calls this:
#   build-spirit.sh <dir> <package> <file.wasm>           build and overwrite
#   build-spirit.sh <dir> <package> <file.wasm> --check   build and fail if the
#                     result differs from the committed binary (CI drift check)
set -euo pipefail
dir=$1 package=$2 file=$3 mode=${4:-}
cd "$(dirname "$0")/$dir"
here=$(pwd)
worlds=$(cd ../.. && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}

# Toolchain comes from rust-toolchain.toml. Strip machine-specific paths
# from panic locations so the bytes do not depend on the checkout path.
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS="--remap-path-prefix=$worlds=/worlds --remap-path-prefix=$cargo_home=/cargo"
export CARGO_TARGET_DIR="$here/target"
export SOURCE_DATE_EPOCH=0

cargo build --release --locked --target wasm32-unknown-unknown -p "$package"
out="$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/${package//-/_}.wasm"

if [ "$mode" = "--check" ]; then
  want=$(sha256sum "$file" | cut -d' ' -f1)
  got=$(sha256sum "$out" | cut -d' ' -f1)
  echo "committed $file $want"
  echo "rebuilt   $file $got"
  if [ "$want" != "$got" ]; then
    echo "$file drift: rebuild with ./build.sh and commit" >&2
    exit 1
  fi
else
  cp "$out" "$file"
  sha256sum "$file"
fi
