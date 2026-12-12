#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:=$PWD/apps/guest/target}"
export CARGO_TARGET_DIR
cargo build --manifest-path apps/guest/Cargo.toml --locked --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir site/guest/pkg --out-name pigeon \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/pigeon_browser_guest.wasm"
test -s site/guest/pkg/pigeon.js
test -s site/guest/pkg/pigeon_bg.wasm
