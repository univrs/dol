#!/usr/bin/env bash
# Build cube.wasm reproducibly (README "Reproducible build").
#   ./build.sh          build and overwrite cube.wasm
#   ./build.sh --check  build and fail if the result differs from the
#                       committed cube.wasm (CI drift check)
exec "$(dirname "$0")/../build-spirit.sh" cube cube-spirit cube.wasm "$@"
