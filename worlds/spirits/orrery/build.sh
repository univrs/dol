#!/usr/bin/env bash
# Build orrery.wasm reproducibly (README "Reproducible build").
#   ./build.sh          build and overwrite orrery.wasm
#   ./build.sh --check  build and fail if the result differs from the
#                       committed orrery.wasm (CI drift check)
exec "$(dirname "$0")/../build-spirit.sh" orrery orrery-spirit orrery.wasm "$@"
