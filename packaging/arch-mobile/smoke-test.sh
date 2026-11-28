#!/bin/sh
# Launch the demo client on a Denial session and grab a screenshot.
#
# `--demo` is synthetic: no token, no network, so this is the safe way to see
# the mobile layout on the device. Needs a build made with `--features demo`.
set -eu

user=${SEREIN_USER:-coffeecode}
uid=$(id -u "$user")
runtime=/run/user/$uid
wayland=${WAYLAND_DISPLAY:-wayland-1}
home=$(getent passwd "$user" | cut -d: -f6)
out=${1:-/tmp/serein-mobile-shot.png}

run() {
	env -i \
		HOME="$home" \
		USER="$user" \
		PATH=/usr/local/bin:/usr/bin:/bin \
		XDG_RUNTIME_DIR="$runtime" \
		WAYLAND_DISPLAY="$wayland" \
		DBUS_SESSION_BUS_ADDRESS="unix:path=$runtime/bus" \
		SEREIN_FORM_FACTOR=${SEREIN_FORM_FACTOR:-phone} \
		"$@"
}

run "$home/serein-mobile/target/release/serein" --demo >/tmp/serein-mobile.log 2>&1 &
pid=$!
echo "serein pid $pid, log /tmp/serein-mobile.log"

# The first frame includes the zoom correction, so let it settle before the
# screenshot; grim needs the client mapped.
sleep 6
run grim "$out" && echo "wrote $out"

sleep 1
if kill -0 "$pid" 2>/dev/null; then
	echo "still running; stop with: kill $pid"
else
	echo "client exited; see /tmp/serein-mobile.log"
	tail -20 /tmp/serein-mobile.log
fi
