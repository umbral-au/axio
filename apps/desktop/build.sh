#!/bin/bash
# Build a local development bundle without changing installed commands.
# --release builds the Mac app for scripts/rehearse.py around the finished
# axio that AXIO_ENGINE names by its full path. It has a local signature only.
# --engine builds only the axio that the tests on Linux and Windows start.
set -euo pipefail
cd "$(dirname "$0")"
scratch=$(mktemp -d "${TMPDIR:-/tmp}/axio-desktop.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export RUSTUP_AUTO_INSTALL=0 CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
unset RUSTUP_TOOLCHAIN
mkdir -p "${CARGO_TARGET_DIR:-target}"
export CARGO_TARGET_DIR="$(cd "${CARGO_TARGET_DIR:-target}" && pwd -P)"
case "${1:-}" in
    "") cargo build --locked --offline ;;
    --with-voice) cargo build --locked --offline --features voice-integrated ;;
    --voice-local) cargo build --locked --offline --features voice-local ;;
    --engine)
        if [[ $(uname -s) == Darwin ]]; then
            echo "On a Mac the engine is built and signed with the app." >&2
            exit 2
        fi
        mkdir -p "$CARGO_TARGET_DIR/debug"
        ;;
    --release)
        if [[ $(uname -s) != Darwin || ! -f ${AXIO_ENGINE:-} ]]; then
            echo "--release needs macOS and AXIO_ENGINE, the full path of a finished axio." >&2
            exit 2
        fi
        export MACOSX_DEPLOYMENT_TARGET=15.0
        cargo build --locked --offline --profile ship
        ;;
    *) echo "Usage: $0 [--with-voice | --voice-local | --engine | --release]" >&2; exit 2 ;;
esac

make_icon() {
    mkdir "$scratch/Axio.iconset"
    xcrun clang -fobjc-arc -Wall -Werror -framework AppKit Icon.m -o "$scratch/icon"
    "$scratch/icon" "$scratch/Axio.iconset"
    iconutil -c icns "$scratch/Axio.iconset" -o "$scratch/Axio.icns"
}

if [[ ${1:-} == --release ]]; then
    make_icon
    version=$(sed -n '/^version = /{s/.*"\(.*\)"/\1/p;q;}' Cargo.toml)
    app="$CARGO_TARGET_DIR/ship/Axio Alpha.app"
    # A file left from an earlier build would be shipped too.
    rm -rf "$app"
    mkdir -p "$app/Contents/"{MacOS,Resources,Helpers}
    install -m 755 "$CARGO_TARGET_DIR/ship/axio-desktop" "$app/Contents/MacOS/Axio"
    install -m 755 "$AXIO_ENGINE" "$app/Contents/Helpers/axio"
    install -m 644 "$scratch/Axio.icns" ../../LICENSE "$app/Contents/Resources/"
    python3 -B ../../scripts/notices.py axio-desktop axio \
        >"$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
    install -m 644 dictation/licences.txt "$app/Contents/Resources/Speech licences.txt"
    install -m 644 dictation/src/text/spelling.txt "$app/Contents/Resources/Spelling list.txt"
    install -m 644 Info.plist "$app/Contents/"
    # Its own name and identity, so it never replaces an earlier Axio.app.
    for entry in "CFBundleName=Axio Alpha" "CFBundleDisplayName=Axio Alpha" \
        CFBundleIdentifier=au.umbral.axio.desktop.alpha \
        "CFBundleShortVersionString=$version" "CFBundleVersion=${version##*.}" \
        "LSMinimumSystemVersion=$MACOSX_DEPLOYMENT_TARGET"; do
        plutil -replace "${entry%%=*}" -string "${entry#*=}" "$app/Contents/Info.plist"
    done
    codesign --force --sign - --timestamp=none "$app"
    codesign --verify --deep --strict "$app"
    echo "Built $app"
    exit
fi

# The two workspaces pin different toolchains. Build the helper from the
# checkout being tested, including local engine changes.
engine_target="$CARGO_TARGET_DIR/engine"
(
    cd ../..
    unset AXIO_REVISION
    if git diff --quiet HEAD -- Cargo.toml Cargo.lock rust-toolchain.toml apps/cli/Cargo.toml apps/cli/src apps/tui crates; then
        export AXIO_REVISION="$(git rev-parse HEAD)"
    fi
    export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_INCREMENTAL=false
    cargo build --locked --offline --target-dir "$engine_target" -p axio
)

case "$(uname -s)" in
Linux|MINGW*|MSYS*)
    suffix=""
    if [[ $(uname -s) != Linux ]]; then suffix=".exe"; fi
    app="$CARGO_TARGET_DIR/debug/axio-desktop$suffix"
    install -m 755 "$engine_target/debug/axio$suffix" "$CARGO_TARGET_DIR/debug/axio$suffix"
    if [[ ${1:-} == --engine ]]; then exit; fi
    ;;
Darwin)
make_icon
plutil -lint Info.plist
app="$CARGO_TARGET_DIR/debug/Axio.app"
if [[ ${1:-} == --voice-local ]]; then
    app="$CARGO_TARGET_DIR/debug/Axio Trial.app"
fi
mkdir -p "$app/Contents/"{MacOS,Resources,Helpers}
install -m 755 "$CARGO_TARGET_DIR/debug/axio-desktop" "$app/Contents/MacOS/Axio"
install -m 755 "$engine_target/debug/axio" "$app/Contents/Helpers/axio"
codesign --force --sign - --timestamp=none "$app/Contents/Helpers/axio"
install -m 644 Info.plist "$app/Contents/"
if [[ ${1:-} == --voice-local ]]; then
    plutil -replace CFBundleIdentifier -string au.umbral.axio.desktop.trial "$app/Contents/Info.plist"
fi
if [[ ${1:-} == --voice-local || ${1:-} == --with-voice ]]; then
    plutil -replace NSMicrophoneUsageDescription -string "Axio listens while you hold a key or button, or during a conversation you start. Your speech stays on this Mac." "$app/Contents/Info.plist"
    plutil -replace LSMinimumSystemVersion -string 26.0 "$app/Contents/Info.plist"
fi
install -m 644 "$scratch/Axio.icns" "$app/Contents/Resources/"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app"

    ;;
*) echo "Unsupported desktop host" >&2; exit 1 ;;
esac

# The sample is editable. Rebuilding must preserve changes to the local copy.
sample="$CARGO_TARGET_DIR/debug/Nocturne"
if [[ ! -e "$sample" && ! -L "$sample" ]]; then
    mkdir "$sample"
    install -m 644 Nocturne/{README.md,guide.json} "$sample/"
fi
echo "Built $app"
