#!/bin/sh
# Launch the AppImage on a disposable runner and require its bundled daemon to
# come up. Needs a display (xvfb-run) and a session bus.
set -eu
image="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
home="$(mktemp -d)"
chmod +x "$image"
HOME="$home" APPIMAGE_EXTRACT_AND_RUN=1 "$image" & app=$!
i=0
until [ -S "$home/.pigeon/daemon.sock" ]; do
  i=$((i + 1))
  [ "$i" -lt 60 ] && kill -0 "$app" || { echo "AppImage did not start its daemon" >&2; exit 1; }
  sleep 1
done
echo "AppImage started its daemon"
kill "$app"
