#!/usr/bin/env python3

"""This script manages Cargo builds
while keeping the artifact directory within the build tree
instead of the source tree.
"""

from pathlib import Path
import shlex
import subprocess
import sys

source_dir = Path(__file__).absolute().parent

args = sys.argv[1:]

# Parse positional arguments: src_dir, build_dir, buildtype are first
# Then come the remaining cargo arguments
if len(args) < 3:
    print("Usage: cargo_build.py <src_dir> <build_dir> <buildtype> [cargo args...]")
    sys.exit(1)

src_dir = Path(args[0])
build_dir = Path(args[1])
buildtype = args[2]

# Remaining args for cargo
cargo_args = list(args[3:])

binary_dir = "debug"

if '--release' in cargo_args:
    binary_dir = "release"

# The filename to use for output (from --rename flag, if present)
# Logic matches the original cargo_build.py
try:
    i = cargo_args.index('--rename')
except ValueError:
    filename = None
else:
    cargo_args.pop(i)
    filename = cargo_args.pop(i)

# The target destination of the produced file is a positional argument
# (Meson placeholder @OUTPUT@ gets replaced with actual path)
# Find the first non-flag argument that looks like an output path
out_path_str = None
out_path_i = -1
for i, arg in enumerate(cargo_args):
    if arg.startswith('@'):
        # Meson placeholder, will be replaced
        out_path_str = arg
        out_path_i = i
        break
    if not arg.startswith('-'):
        # Could be output path
        out_path_str = arg
        out_path_i = i
        break

if out_path_str:
    cargo_args.pop(out_path_i)

subprocess.run(['sh', "{}/cargo.sh".format(source_dir.as_posix()),
    str(src_dir), str(build_dir), buildtype, 'build']
    + cargo_args,
    check=True)

# Copy the built artifact to the output location
if out_path_str:
    # Output path is relative to build directory
    out_path = build_dir / out_path_str if not Path(out_path_str).is_absolute() else Path(out_path_str)
    out_basename = out_path.name
    filename = filename or out_basename
    cargo_target_dir = build_dir / "cargo-target"
    subprocess.run(['cp', '-a',
        str(cargo_target_dir / binary_dir / filename),
        str(out_path)],
        check=True)

