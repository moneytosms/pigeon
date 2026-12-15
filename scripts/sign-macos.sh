#!/bin/sh
# Sign Pigeon's macOS executables with a Developer ID certificate, then
# optionally notarize packages. Used by .github/workflows/release.yml.
#
#   sign-macos.sh sign BINARY...      codesign with the hardened runtime
#   sign-macos.sh notarize ZIP...     submit to Apple and require "Accepted"
#   sign-macos.sh cleanup             delete the temporary keychain
#
# Signing needs APPLE_CERTIFICATE_P12_BASE64, APPLE_CERTIFICATE_PASSWORD and
# APPLE_SIGNING_IDENTITY. Notarizing also needs APPLE_ID, APPLE_TEAM_ID and
# APPLE_APP_PASSWORD. With no certificate the script does nothing, so builds
# without secrets stay unsigned rather than failing.
set -eu
IDENTIFIER=dev.moneytosms.pigeon.preview
keychain="${RUNNER_TEMP:?}/pigeon-signing.keychain-db"

have_certificate() {
  [ -n "${APPLE_CERTIFICATE_P12_BASE64:-}" ]
}

unlock() {
  [ -f "$keychain" ] && return 0
  : "${APPLE_CERTIFICATE_PASSWORD:?}" "${APPLE_SIGNING_IDENTITY:?}"
  password="$(openssl rand -hex 24)"
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings -lut 1800 "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  p12="$(mktemp "$RUNNER_TEMP/cert.XXXXXX")"
  printf '%s' "$APPLE_CERTIFICATE_P12_BASE64" | base64 --decode > "$p12"
  security import "$p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
  rm -f "$p12"
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" > /dev/null
  # Search the temporary keychain first; keep the runner's own list after it.
  eval "set -- $(security list-keychains -d user | tr '\n' ' ')"
  security list-keychains -d user -s "$keychain" "$@"
}

case "${1:-}" in
  sign)
    shift
    if ! have_certificate; then
      echo "::notice::macOS signing skipped: APPLE_CERTIFICATE_P12_BASE64 is not set"
      exit 0
    fi
    unlock
    for binary in "$@"; do
      codesign --force --options runtime --timestamp --keychain "$keychain" \
        --sign "$APPLE_SIGNING_IDENTITY" --identifier "$IDENTIFIER.$(basename "$binary")" "$binary"
      codesign --verify --strict --verbose=2 "$binary"
    done
    ;;
  notarize)
    shift
    if ! have_certificate || [ -z "${APPLE_ID:-}" ]; then
      echo "::notice::macOS notarization skipped: signing or APPLE_ID secrets are not set"
      exit 0
    fi
    : "${APPLE_TEAM_ID:?}" "${APPLE_APP_PASSWORD:?}"
    for package in "$@"; do
      result="$(xcrun notarytool submit "$package" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
        --password "$APPLE_APP_PASSWORD" --wait --output-format json)"
      status="$(printf '%s' "$result" | python3 -c 'import json,sys;print(json.load(sys.stdin).get("status",""))')"
      echo "$(basename "$package"): $status"
      [ "$status" = Accepted ] || { echo "::error::notarization of $package returned $status"; exit 1; }
    done
    ;;
  cleanup)
    [ -f "$keychain" ] && security delete-keychain "$keychain"
    exit 0
    ;;
  *)
    echo "usage: $0 sign BINARY... | notarize ZIP... | cleanup" >&2
    exit 2
    ;;
esac
