#!/bin/sh
# Builds Cubby's Flatpak from this checkout and installs it for the current
# user. Fetches Skaera (the UI toolkit) beside this checkout the first time,
# and Flathub's builder if it isn't installed. Rust and everything else come
# from the Flatpak SDK, so the host needs only flatpak and git.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)

# Inside a toolbox or distrobox, flatpak is the host's.
host() {
    if [ -f /run/.containerenv ] && command -v distrobox-host-exec >/dev/null 2>&1; then
        distrobox-host-exec "$@"
    else
        "$@"
    fi
}

skaera=$(dirname "$root")/skaera
if [ ! -d "$skaera" ]; then
    echo "Fetching Skaera, Cubby's UI toolkit, into $skaera"
    git clone --depth 1 https://github.com/Mars7x/skaera "$skaera"
fi

host flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
if ! host flatpak info org.flatpak.Builder >/dev/null 2>&1; then
    host flatpak install --user --noninteractive flathub org.flatpak.Builder
fi

# Absolute paths: run on the host, the builder doesn't start in this folder.
host flatpak run org.flatpak.Builder --user --install --force-clean \
    --state-dir="$root/target/flatpak-state" --install-deps-from=flathub \
    "$root/target/flatpak-build" "$root/packaging/flatpak/io.github.Mars7x.Cubby.yml"
echo "Installed Cubby. Open it from the app grid, or: flatpak run io.github.Mars7x.Cubby"
