#!/bin/sh

# This script manages Cargo operations
# while keeping the artifact directory within the build tree
# instead of the source tree

set -eu

SRC_DIR="$1"
BUILD_DIR="$2"
BUILDTYPE="$3"

shift 3

# First argument after shift is the cargo subcommand (build, test, run, etc.)
# If no arguments, default to 'build'
if [ $# -eq 0 ]; then
    set -- build
fi

COMMAND="$1"
shift

export CARGO_TARGET_DIR="${BUILD_DIR}/cargo-target"

if [ "$BUILDTYPE" = "release" ]; then
    set -- --release "$@"
fi

if [ -f "${SRC_DIR}/Cargo.lock" ] && [ "$COMMAND" != "update" ]; then
    set -- --locked "$@"
fi

# Keep Cargo options before any `--` so they aren't passed to the test or run
# target.
set -- "$COMMAND" --manifest-path "${SRC_DIR}/Cargo.toml" "$@"

cargo "$@"

