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

# Denial's mobile shell paints its status bar and gesture band over the client
# surface. These are physical pixels; tune with a screenshot, not by guessing.
: "${SEREIN_SAFE_TOP:=150}"
: "${SEREIN_SAFE_BOTTOM:=0}"
export SEREIN_SAFE_TOP SEREIN_SAFE_BOTTOM

# Keep the data root inside the user's home; the phone has no XDG_DATA_HOME
# surprise and this also makes backup/restore of the SQLite cache obvious.
: "${SEREIN_DATA_DIR:=$HOME/.local/share/serein}"
export SEREIN_DATA_DIR

exec /usr/bin/serein "$@"
