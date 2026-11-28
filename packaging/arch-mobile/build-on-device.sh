#!/bin/bash
# Build and stage Serein for a phone or tablet without makepkg.
#
# Run on the device (or a slow ssh session with tmux). Re-runs reuse the cargo
# cache, so only the first run is slow.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
prefix=${PREFIX:-/usr/local}

deps=(
	base-devel cmake clang libclang git pkgconf
	gtk4 webkitgtk-6.0 alsa-lib libxkbcommon fontconfig
	vulkan-icd-loader hicolor-icon-theme
)

need=()
for dep in "${deps[@]}"; do
	pacman -Qq "$dep" >/dev/null 2>&1 || need+=("$dep")
done
if ((${#need[@]})); then
	echo "installing: ${need[*]}"
	sudo pacman -S --needed --noconfirm "${need[@]}"
fi

cd "$root"

# 4 jobs keeps a 12 GiB phone out of the OOM killer during the BoringSSL and
# deepfilternet builds. Raise it on a bigger machine.
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
cargo build --release --locked -p serein

echo
echo "staging into $prefix (sudo)"
sudo install -Dm755 target/release/serein "$prefix/bin/serein"
sudo install -Dm755 "$here/serein-mobile.sh" "$prefix/bin/serein-mobile"
sudo install -Dm644 "$here/serein.desktop" \
	"$prefix/share/applications/cz.viceverse.serein.desktop"
for size in 32 64 128 256 512; do
	sudo install -Dm644 "packaging/linux/hicolor/${size}x${size}/apps/serein.png" \
		"$prefix/share/icons/hicolor/${size}x${size}/apps/cz.viceverse.serein.png"
done

# Denial's home grid reads the desktop entries; keep the caches honest.
command -v gtk-update-icon-cache >/dev/null &&
	sudo gtk-update-icon-cache -q -t -f "$prefix/share/icons/hicolor" || true
command -v update-desktop-database >/dev/null &&
	sudo update-desktop-database "$prefix/share/applications" || true

echo
echo "Run it the way Denial's launcher will:"
echo "  serein-mobile"
echo "Offline check with synthetic data:"
echo "  SEREIN_FORM_FACTOR=phone serein --demo"
