#!/bin/bash
# Build the development app, then package it with its helper and sample.
# This changes only the Cargo target directory.
set -euo pipefail
cd "$(dirname "$0")"
voice=""
launch=""
for option in "$@"; do
    case "$option" in
        --with-voice) voice=$option ;;
        --check-launch) launch=$option ;;
        *) echo "Usage: $0 [--with-voice] [--check-launch]" >&2; exit 2 ;;
    esac
done
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
./build.sh ${voice:+"$voice"}
case "$(uname -s)" in
    # Git Bash launches native Python with Windows paths.
    MINGW*|MSYS*) CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"; system=windows ;;
    Darwin) system=macos ;;
    *) system=linux ;;
esac
python3 -B package.py "$CARGO_TARGET_DIR" --system "$system" \
    ${voice:+"$voice"} ${launch:+"$launch"}
