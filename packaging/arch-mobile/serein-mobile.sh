#!/bin/sh
# Serein mobile launcher.
#
# Keeps phone-specific defaults in one place so the desktop entry, the Denial
# home grid and a terminal launch all behave the same. Every value can be
# overridden from the environment; nothing here touches the desktop package.

# Form factor: phone | tablet | desktop. `auto` (default without this wrapper)
# decides from the window shape.
: "${SEREIN_FORM_FACTOR:=phone}"
export SEREIN_FORM_FACTOR

# Denial's session already runs on PanVK for its own Impeller renderer. Leave
# wgpu on its Linux default (Vulkan) and only pin a backend when asked to.
#   WGPU_BACKEND=gl serein-mobile     # EGL / panfrost_dri.so fallback
if [ -n "${WGPU_BACKEND:-}" ]; then
	export WGPU_BACKEND
fi

# Surface-logical pixels kept clear for the shell's own chrome. Denial documents
# a 48 logical pixel status bar; the app auto-detects nothing else.
: "${SEREIN_SAFE_TOP:=48}"
: "${SEREIN_SAFE_BOTTOM:=0}"
export SEREIN_SAFE_TOP SEREIN_SAFE_BOTTOM

# Keep the data root inside the user's home; the phone has no XDG_DATA_HOME
# surprise and this also makes backup/restore of the SQLite cache obvious.
: "${SEREIN_DATA_DIR:=$HOME/.local/share/serein}"
export SEREIN_DATA_DIR

# PATH lookup: the package installs /usr/bin/serein, a source build may only
# be symlinked into /usr/local/bin.
# Keep a log so a launch from the shell grid can be inspected afterwards.
log="${XDG_CACHE_HOME:-$HOME/.cache}/serein-mobile.log"
mkdir -p "$(dirname "$log")"
exec serein "$@" >>"$log" 2>&1
