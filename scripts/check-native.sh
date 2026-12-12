#!/bin/sh
# Optional Linux integration gate. Always use a fresh display, not the user's.
set -eu
cd "$(dirname "$0")/.."
case "${1:-}" in
    ""|--headless) ;;
    *) echo 'Usage: sh scripts/check-native.sh [--headless]' >&2; exit 2;;
esac
if [ "$(uname -s)" != Linux ]; then
    echo "Linux only; use the native preview README on macOS." >&2
    exit 2
fi
if [ -n "${WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS:-}" ]; then
    echo "Refusing to run without the WebKit sandbox." >&2
    exit 2
fi

pnpm build
cargo build --locked -p pigeon-cli
manifest=apps/desktop/src-tauri/Cargo.toml
cargo fmt --manifest-path "$manifest" -- --check
cargo clippy --manifest-path "$manifest" --all-targets --locked -- -D warnings
cargo test --manifest-path "$manifest" --locked
cargo build --manifest-path "$manifest" --locked
# Respect Cargo's configured target directory, including CARGO_TARGET_DIR.
binary() {
    cargo metadata --format-version 1 --no-deps --locked --manifest-path "$1" |
        python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"] + "/debug/" + sys.argv[1])' "$2"
}
cli=$(binary Cargo.toml pigeon)
desktop=$(binary "$manifest" pigeon-desktop-preview)
python3 scripts/native-smoke.py "$cli" "$desktop" --headless
if [ "${1:-}" = --headless ]; then exit 0; fi

# Don't inherit an existing desktop, accessibility bus or window-system session.
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS AT_SPI_BUS_ADDRESS
export GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
timeout 100s xvfb-run -a -s '-screen 0 1440x900x24 -nolisten tcp' \
    dbus-run-session -- python3 scripts/native-smoke.py "$cli" "$desktop" --graphical

# Verify the feature-gated binary separately; default builds must stay isolated.
cargo clippy --locked --manifest-path "$manifest" --features paired --all-targets -- -D warnings
cargo test --locked --manifest-path "$manifest" --features paired
cargo build --locked --manifest-path "$manifest" --features paired
# An exclusive test display ensures codes never touch the desktop clipboard.
timeout 160s xvfb-run -a -s '-screen 0 1440x900x24 -nolisten tcp' \
    dbus-run-session -- env PIGEON_PRIVATE_XVFB=1 \
    python3 -B scripts/native-smoke.py "$cli" "$desktop" --paired
