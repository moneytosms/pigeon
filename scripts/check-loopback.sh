#!/bin/sh
# Synthetic identities only. No shared provider, credentials or public relay.
set -eu
unset PIGEON_FIXTURE_GUEST
cd "$(dirname "$0")/.."
manifest=spikes/iroh/Cargo.toml
cargo run --locked --manifest-path "$manifest" --bin pigeon-iroh-proof
cases=$(cargo test --locked --manifest-path "$manifest" --bin pigeon-iroh-proof -- --ignored --list)
printf '%s\n' "$cases" | grep -Fxq 'stalled_relay_fails_closed: test' || {
  echo "Missing stalled relay test" >&2
  exit 1
}
cargo test --locked --manifest-path "$manifest" --bin pigeon-iroh-proof \
  stalled_relay_fails_closed -- --ignored --exact
# libtest considers zero matches successful. Explicitly require the cases before
# running the ignored suite. The manual stdin review lives in another target.
run_cases() {
  target=$1
  shift
  if [ "$target" = lib ]; then
    cases=$(cargo test --locked --manifest-path "$manifest" --lib -- --ignored --list)
  else
    cases=$(cargo test --locked --manifest-path "$manifest" --test "$target" -- --ignored --list)
  fi
  for case_name in "$@"; do
    printf '%s\n' "$cases" | grep -Fxq "$case_name: test" || {
      echo "Missing isolated test in $target: $case_name" >&2
      exit 1
    }
  done
  # Name cases explicitly so a future manual test cannot run by accident.
  if [ "$target" = lib ]; then
    cargo test --locked --manifest-path "$manifest" --lib -- --ignored --test-threads=1 --exact "$@"
  else
    cargo test --locked --manifest-path "$manifest" --test "$target" -- --ignored --test-threads=1 --exact "$@"
  fi
}

run_cases processes approved_retry_and_revoke refused_before_roster
run_cases lib tests::local_burst tests::rolling_pair tests::interrupted_receipt tests::offline_queue \
  tests::decline_and_pin tests::interrupted_join tests::code_pair tests::relay_pair
cargo test --locked --manifest-path "$manifest" --lib -- --exact pair::code_requires_live_invite_and_owner_pin tests::paired_text_limits tests::relay_origin_boundaries
cargo test --locked --manifest-path "$manifest" --bin chat
cargo test --locked --manifest-path "$manifest" --test identity_gate
run_cases chat_cli approved_duplex_and_clean_exit refusal_stops_both_sides \
  invalid_invite_or_pin_denies_admission relay_selection_refuses_invalid_origins_before_prompts

# The actual two-host exercise is ignored; run only address and file checks.
cargo test --locked --manifest-path "$manifest" --features private-lan-trial --test lan
