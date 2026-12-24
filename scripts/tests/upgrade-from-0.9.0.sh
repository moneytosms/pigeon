#!/bin/sh
# `pigeon update` runs the installer inside the OLD binary, and 0.9.0's refuses
# any zip holding a file it doesn't know. Install 0.9.0 in a disposable home and
# let its own installer upgrade to the packages in DIR.
#   upgrade-from-0.9.0.sh DIR
set -eu
packages="$(cd "$1" && pwd)"
HOME="$(mktemp -d)"
export HOME PIGEON_HOME="$HOME/.pigeon"
trap 'rm -rf "$HOME"' EXIT
old="$HOME/install.py"
curl -fsSL --retry 3 --retry-all-errors -o "$old" https://github.com/moneytosms/pigeon/releases/download/v0.9.0/install.py
for flavor in lean desktop; do
  python3 -I "$old" "$flavor" --version v0.9.0
  python3 -I "$old" upgrade --from-dir "$packages"
  "$HOME/.local/bin/pigeon" --version
  python3 -I "$old" uninstall
done
echo "0.9.0 upgrades to these packages."
