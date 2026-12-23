#!/bin/sh
# curl -fsSL https://github.com/moneytosms/pigeon/releases/latest/download/install.sh | sh
# Fetches install.py from the latest release and runs it. Pass "lean" for no desktop:
#   curl -fsSL .../install.sh | sh -s -- lean
set -eu
main() {
  command -v python3 >/dev/null || { echo "Pigeon needs Python 3.9 or newer (python3)." >&2; exit 1; }
  tmp="$(mktemp -d)"
  trap 'rm -f "$tmp/install.py"; rmdir "$tmp"' EXIT
  curl -fsSL -o "$tmp/install.py" https://github.com/moneytosms/pigeon/releases/latest/download/install.py
  [ $# -gt 0 ] || set -- desktop
  python3 -I "$tmp/install.py" "$@"
}
main "$@"
