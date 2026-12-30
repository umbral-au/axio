#!/bin/bash
# Install what Axio Desktop needs on an Ubuntu runner. A package mirror can
# hang for as long as the job may run, so a download gets three minutes and
# one retry. Only the download is cut off, never a half-done installation.
set -euo pipefail
packages=(
    # Build
    libxkbcommon-x11-dev libfontconfig1-dev libwayland-dev libasound2-dev
    libx11-xcb-dev libxcb-xkb-dev libxcb-xinput-dev libxcb-randr0-dev
    libxcb-render0-dev libxcb-shape0-dev
    # Voice tests with generated speech
    libspeexdsp1 espeak-ng libsdl2-2.0-0
    # Window trials
    xvfb xauth mesa-vulkan-drivers fonts-dejavu-core
)
download() {
    # shellcheck disable=SC2016
    sudo timeout --kill-after=10 180 bash -c \
        'apt-get update && apt-get install --yes --download-only "$@"' download "${packages[@]}"
}
if ! download; then
    echo "::warning::The package download failed or took over three minutes. Trying once more."
    download
fi
sudo apt-get install --yes --no-download "${packages[@]}"
