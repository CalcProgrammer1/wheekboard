#!/bin/sh

# This script manages Cargo operations
# while keeping the artifact directory within the build tree
# instead of the source tree

set -eu

SRC_DIR="$1"
BUILD_DIR="$2"
BUILDTYPE="$3"

shift 3

# Use manifest-path pointing to repo root (where Cargo.toml lives)
# Use target-dir pointing to build directory for artifacts
TARGET_ARGS="--manifest-path ${SRC_DIR}/Cargo.toml --target-dir ${BUILD_DIR}/cargo-target"

# --locked ensures Cargo.lock is used, but skip it for Debian builds where dh-cargo manages dependencies
if [ -f "${SRC_DIR}/Cargo.lock" ]; then
    TARGET_ARGS="${TARGET_ARGS} --locked"
fi

if [ "$BUILDTYPE" = "release" ]; then
    TARGET_ARGS="${TARGET_ARGS} --release"
fi

# First argument after shift is the cargo subcommand (build, test, run, etc.)
# If no arguments, default to 'build'
if [ $# -eq 0 ]; then
    set -- build
fi

cargo "$@" ${TARGET_ARGS}

