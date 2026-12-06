#!/usr/bin/env bash
# Build sprout.wasm reproducibly (README "Build").
#   ./build.sh          build and overwrite sprout.wasm
#   ./build.sh --check  build and fail if the result differs from the
#                       committed sprout.wasm (drift check)
exec "$(dirname "$0")/../build-spirit.sh" sprout sprout-spirit sprout.wasm "$@"
