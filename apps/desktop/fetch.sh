#!/bin/bash
# Prepare both workspaces before the offline build.
set -euo pipefail
cd "$(dirname "$0")"
unset RUSTUP_TOOLCHAIN
host=$(rustc -vV | awk '/^host:/ {print $2}')
(cd ../.. && cargo fetch --locked --target "$host")

if [[ $host != *-apple-darwin ]]; then
    cargo fetch --locked --target "$host"
    exit 0
fi

# The Mac's check asks which features the app gets on every system, and Cargo
# needs the packages of each system to answer that offline.
cargo fetch --locked

# GPUI's Apple shader build runs unfiltered cargo metadata from its own
# published crate. Resolve that lockfile too, using the exact crate Cargo
# selected for this host rather than guessing a registry cache path.
apple_manifest=$(
    cargo metadata --locked --format-version 1 --filter-platform "$host" |
        python3 -c '
import json, sys
packages = json.load(sys.stdin)["packages"]
manifest, = (p["manifest_path"] for p in packages if p["name"] == "gpui_platform_apple")
print(manifest)
'
)
cargo metadata --locked --format-version 1 --manifest-path "$apple_manifest" >/dev/null
