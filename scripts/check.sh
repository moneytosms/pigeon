#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node --test scripts/tests/field-check.test.mjs scripts/tests/provider-status.test.mjs
set -- apps/desktop/tests/*.test.mjs
[ -f "$1" ] || { echo "Missing desktop tests" >&2; exit 1; }
pnpm --filter @pigeon/desktop --fail-if-no-match run test
pnpm --filter @pigeon/desktop --fail-if-no-match run build
