#!/bin/sh
# Synthetic identities only. No shared provider, credentials or public relay.
set -eu
unset PIGEON_FIXTURE_GUEST
cd "$(dirname "$0")/.."
manifest=spikes/iroh/Cargo.toml
cargo run --locked --manifest-path "$manifest" --bin pigeon-iroh-proof
# libtest considers zero matches successful. Explicitly require the cases before
# running the ignored suite. The manual stdin review lives in another target.
cases=$(cargo test --locked --manifest-path "$manifest" --test processes -- --ignored --list)
for case_name in approved_retry_and_revoke refused_before_roster; do
  printf '%s\n' "$cases" | grep -Fxq "$case_name: test" || {
    echo "No isolated process test: $case_name" >&2
    exit 1
  }
done
cargo test --locked --manifest-path "$manifest" --test processes -- --ignored --test-threads=1

# The actual two-host exercise is ignored; run only address and file checks.
cargo test --locked --manifest-path "$manifest" --features private-lan-trial --test lan

# The human-only binary is opt-in, with synthetic identities and loopback only.
cargo test --locked --manifest-path "$manifest" --bin chat
cargo test --locked --manifest-path "$manifest" --test chat_cli -- --ignored --test-threads=1
cargo test --locked --manifest-path "$manifest" --lib -- --ignored --test-threads=1
