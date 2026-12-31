#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
# GitHub runs the two halves of --voice-local side by side on Linux and Windows.
part=both
if [[ $# == 2 && $1 == --part && ( $2 == plain || $2 == voice ) && $(uname -s) != Darwin ]]; then
    part=$2
    set -- --voice-local
fi
if [[ ( $# -gt 1 && $1 != --window ) || ( -n ${1:-} && ${1:-} != --shipped && ${1:-} != --voice-local && ${1:-} != --speech && ${1:-} != --models && ${1:-} != --window && ${1:-} != --voice-window ) ]]; then
    echo "Usage: $0 [--shipped | --voice-local | --part plain | --part voice | --speech | --models | --window [TRIAL...] | --voice-window]" >&2
    exit 2
fi
scratch=$(mktemp -d "${TMPDIR:-/tmp}/axio-desktop-check.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export RUSTUP_AUTO_INSTALL=0 CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
unset RUSTUP_TOOLCHAIN
# Refuse a build folder that another checkout may share, for the reason that
# scripts/check.sh gives. Cargo knows every setting that moves it. A job on
# GitHub has one checkout and builds in a new folder beside it.
if [[ ${GITHUB_ACTIONS:-} != true ]]; then
    cargo metadata --locked --offline --no-deps --format-version 1 | python3 -c '
import json, sys
from pathlib import Path
root = Path("../..").resolve()
folders = json.load(sys.stdin)
for name in ("target_directory", "build_directory"):
    folder = Path(folders[name]).resolve()
    if root not in folder.parents:
        sys.exit(f"""Cargo would build in {folder}, outside this checkout ({root}).
A folder shared with another checkout can make these checks test its code.
Unset CARGO_TARGET_DIR and CARGO_BUILD_BUILD_DIR, and remove build.build-dir
from Cargo configuration files, to build in apps/desktop/target.""")
'
fi
# With AXIO_KEEP_GOING=1, as on GitHub, one run shows every fault: a failed
# check is noted, the rest still run, and `finish` fails. A failed build always
# ends the run, since the checks after it need the result.
keep_going=${AXIO_KEEP_GOING:-}
unset AXIO_KEEP_GOING
failed=()
check() {
    local status=0
    "$@" || status=$?
    if ((status == 0)); then return; fi
    if [[ $keep_going != 1 ]]; then exit "$status"; fi
    failed+=("$*")
}
finish() {
    if ((${#failed[@]} == 0)); then exit 0; fi
    printf 'Failed: %s\n' "${failed[@]}" >&2
    exit 1
}
if [[ ${1:-} == --window || ${1:-} == --voice-window ]]; then
    if [[ $(uname -s) == MINGW* || $(uname -s) == MSYS* ]]; then
        export CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
    fi
    if [[ $1 == --voice-window ]]; then
        cargo build --locked --offline --features window-trial,voice-integrated
        # No program below may wait for what a person types.
        python3 -B tests/window/voice_trials.py "$scratch" </dev/null
    else
        shift
        # A wrong name shows before the build, which takes minutes.
        if (($#)); then python3 -B tests/window/trials.py --list "$@" </dev/null; fi
        if [[ $(uname -s) == Darwin ]]; then
            cargo build --locked --offline --features navigation-trial
            cp "$CARGO_TARGET_DIR/debug/axio-desktop" "$scratch/appkit-trial"
        fi
        cargo build --locked --offline --features window-trial
        (
            export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_INCREMENTAL=false
            engine_target="$(cd "$CARGO_TARGET_DIR" && pwd -P)/engine"
            cd ../..
            cargo build --locked --offline --target-dir "$engine_target" -p axio
        )
        python3 -B tests/window/trials.py "$scratch" "$@" </dev/null
    fi
    finish
fi
# The tests start Git thousands of times on small folders. On GitHub's Windows
# machines that is a quarter faster on the disk that has the runner's own
# temporary files than on drive C:.
if [[ ${GITHUB_ACTIONS:-} == true && ( $(uname -s) == MINGW* || $(uname -s) == MSYS* ) ]]; then
    export TEMP="$RUNNER_TEMP" TMP="$RUNNER_TEMP"
fi
filtered() {
    # Cargo succeeds even when a filter matches no tests.
    "$@" | tee "$scratch/tests" || return $?
    if ! grep -Eq '^test result: ok\. [1-9][0-9]* passed;' "$scratch/tests"; then
        echo "No test passed. Check the filter in $*." >&2
        return 1
    fi
}
# Local voice adds these tests, or changes what they expect or look at, such as
# the keymap. The rest have run without it, so its check leaves them out. Cargo
# runs each test with one of these in its name, and .github/ci/voice_tests.py
# finds one that is missing.
voice_tests=(
    voice:: local:: tables:: keys::tests:: keys::shown:: shortcuts::
    chats::chat::tests::recall_and_search_only_use_questions_in_this_chat
    decision::tests::only_the_shortcut_itself_and_ctrl_say_that_it_came_up
    picker::commands::tests::the_magnifier_only_means_search
    picker::commands::tests::stop_is_the_menu_action_for_a_live_turn_only
    settings::reset::tests:: storage::preferences::tests::
    transcript::tests::local_dialogue_is_visible_but_never_contains_action_links_or_agent_runs
)
if [[ ${1:-} == --models ]]; then
    : "${AXIO_WHISPER_CLI:?Set the local recognition executable}"
    : "${AXIO_WHISPER_MODEL:?Set the local speech model file}"
    : "${AXIO_ESPEAK_NG:?Set the local speech synthesizer}"
    : "${AXIO_LLAMA_COMPLETION:?Set the local completion executable}"
    : "${AXIO_LOCAL_GGUF:?Set the local conversation model file}"
    unset AXIO_VOICE_SOURCE AXIO_SDL2
    if [[ $(uname -s) == MINGW* || $(uname -s) == MSYS* ]]; then
        export CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
    fi
    AXIO_TEST_MODELS=1 filtered cargo test --locked --offline --features audio-fixtures \
        conversation::model_trial:: -- --ignored --test-threads=1 --nocapture
    if [[ -n ${AXIO_SPEEXDSP:-} ]]; then
        AXIO_TEST_MODELS=1 filtered cargo test --locked --offline --features audio-fixtures \
            generated_speech_and_delayed_echo -- --nocapture
    fi
    exit 0
fi
native() {
    local source=$1 name expected
    name=${source##*/}
    name=${name%.*}
    if [[ $source == *.swift ]]; then
        expected="$name passed."
        xcrun swiftc -target "$(uname -m)-apple-macosx26.0" -parse-as-library -warnings-as-errors \
            src/LocalSpeech.swift src/Conversation.swift "$source" -o "$scratch/$name" || return $?
    else
        expected="$name passed"
        if [[ $name == Quit ]]; then expected="System Quit passed."; fi
        xcrun clang -fobjc-arc -Wall -Werror -framework AppKit "$source" -o "$scratch/$name" || return $?
    fi
    "$scratch/$name" | tee "$scratch/native-output" || return $?
    if ! grep -Fxq "$expected" "$scratch/native-output"; then
        echo "Missing '$expected' from $source." >&2
        return 1
    fi
}
check_native() {
    if [[ ! -f $1 ]]; then
        echo "No native tests found for $1." >&2
        exit 1
    fi
    local source
    for source in "$@"; do
        native "$source" || failed+=("native $source")
    done
    if [[ $keep_going != 1 && ${#failed[@]} -gt 0 ]]; then finish; fi
}
if [[ ${1:-} == --speech ]]; then
    if [[ $(uname -s) != Darwin ]]; then
        echo "Use --voice-local to test the portable speech adapter." >&2
        exit 2
    fi
    check_native tests/*Trial.swift
    finish
fi
# The plain half has every lint, since one set of checked dependencies serves
# them all. The voice half only builds and runs the tests with local voice.
plain() {
    [[ $part != voice ]]
}
if plain; then check cargo fmt --all -- --check; fi
lint() {
    check cargo clippy --locked --offline --all-targets --no-deps "$@" -- -D warnings
}
# Always choose the whole workspace, never dictation alone. By itself it gets
# other features in what it depends on, and Cargo builds the speech engine again.
if plain; then check cargo clippy --locked --offline --workspace --all-targets -- -D warnings; fi
test_workspace() {
    # The skipped test needs a speech model, which no check downloads.
    check cargo test --no-fail-fast --locked --offline --workspace -- --include-ignored \
        --exact --skip a_short_hold_without_speech_gives_no_words
    # The app shares these with the command, whose check uses another compiler.
    # They need nothing of the speech engine, so it isn't built again.
    check cargo test --no-fail-fast --locked --offline -p axio-files -p axio-git -p axio-protocol \
        -p axio-worktrees
    check cargo test --no-fail-fast --locked --offline --manifest-path=../../Cargo.toml -p axio-term
}
# The window trials are linted here, where the dependencies are checked anyway.
if plain; then lint --features window-trial; fi
if [[ $(uname -s) != Darwin ]]; then
    if [[ ${1:-} == --voice-local ]] && plain; then
        lint --features window-trial,voice-integrated
    fi
    # Git Bash launches native Rust tools with Windows paths.
    suffix=""
    if [[ $(uname -s) != Linux ]]; then
        suffix=".exe"
        mkdir -p "$CARGO_TARGET_DIR"
        export CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
    fi
    # No test starts the app. GitHub's window job builds it as it ships and opens
    # it, so the jobs beside that one leave it out.
    app=()
    if [[ $part == plain || ${1:-} == --shipped ]]; then app=(--engine); fi
    if [[ $part == voice ]]; then app=(--voice-local); fi
    ./build.sh ${app[@]+"${app[@]}"}
    export AXIO_TEST_ENGINE="$CARGO_TARGET_DIR/debug/axio$suffix"
    "$AXIO_TEST_ENGINE" --version
    if plain; then test_workspace; fi
    if [[ ${1:-} == --voice-local ]] && plain; then lint --features voice-local; fi
    if [[ ${1:-} == --voice-local && $part != plain ]]; then
        check filtered cargo test --no-fail-fast --locked --offline --features voice-local -- --include-ignored "${voice_tests[@]}"
        if plain; then ./build.sh --voice-local; fi
        if [[ ${AXIO_TEST_PORTABLE_AUDIO:-} == 1 ]]; then
            : "${AXIO_SPEEXDSP:?Set an absolute SpeexDSP library path}"
            : "${AXIO_ESPEAK_NG:?Set an absolute eSpeak NG path}"
            : "${AXIO_SDL2:?Set an absolute SDL2 library path}"
            SDL_AUDIODRIVER=dummy check filtered cargo test --no-fail-fast --locked --offline --features audio-fixtures local::duplex::fixture -- --nocapture
        fi
    fi
    finish
fi
lint --features navigation-trial
lint --features window-trial,voice-integrated
check_native tests/*.m
# Only the Mac app is released, so only its dependencies need licences.
check python3 -B ../../scripts/notices.py axio-desktop axio >/dev/null
check python3 -B ../../.github/ci/shipped.py axio-desktop
./build.sh
export AXIO_TEST_ENGINE="$CARGO_TARGET_DIR/debug/Axio.app/Contents/Helpers/axio"
codesign --verify --strict "$AXIO_TEST_ENGINE"
"$AXIO_TEST_ENGINE" --version
test_workspace

# Exercise the same text services and local adapter used by the other hosts.
# They test these themselves, so --shipped leaves this second round out. It is
# the only one that runs every test with local voice, so it leaves out none.
if [[ ${1:-} != --shipped ]]; then
    lint --features portable-ui,voice-local
    check cargo test --no-fail-fast --locked --offline --features portable-ui,voice-local -- --include-ignored
fi

# Explicit because this gate needs the macOS 26 SDK and installed English
# voices. It never opens the input device or downloads an asset.
if [[ ${1:-} == --voice-local ]]; then
    # A Mac can lack what a speech trial needs, such as the on-device model.
    # The checks after it work there too, so they run before this one fails.
    keep_going=1
    check_native tests/*Trial.swift
    lint --features voice-local
    ./build.sh --voice-local
    export AXIO_TEST_ENGINE="$CARGO_TARGET_DIR/debug/Axio Trial.app/Contents/Helpers/axio"
    check cargo test --no-fail-fast --locked --offline --features voice-local -- --include-ignored
fi
finish
