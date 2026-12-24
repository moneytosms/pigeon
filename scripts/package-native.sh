#!/bin/sh
# Wrap the built desktop app as a .dmg (macOS) or .AppImage (Linux) in packages/.
# Run by .github/workflows/release.yml after build-distribution.py.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/packages"
# Left in place: the runner is disposable.
work="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/pigeon-native.XXXXXX")"
case "$(uname -m)" in x86_64) arch=x64 ;; arm64 | aarch64) arch=arm64 ;; *) exit 1 ;; esac

checksum() { (cd "$out" && { sha256sum "$1" 2>/dev/null || shasum -a 256 "$1"; } > "$1.sha256"); }

if [ "$(uname)" = Darwin ]; then
  name="pigeon-desktop-macos-$arch.dmg"
  mkdir "$work/image"
  ditto -x -k "$out/pigeon-desktop-macos-$arch.zip" "$work/image"
  # Ad-hoc seal the bundle so Gatekeeper reports "unverified", not "damaged".
  [ -n "${APPLE_CERTIFICATE_P12_BASE64:-}" ] ||
    codesign --force --deep --sign - "$work/image/Pigeon.app"
  ln -s /Applications "$work/image/Applications"
  # CI runners scan new files and fail with "Resource busy" for a few seconds.
  tries=0
  until hdiutil create -volname Pigeon -srcfolder "$work/image" -format UDZO "$out/$name"; do
    tries=$((tries + 1))
    [ "$tries" -lt 5 ] || exit 1
    sleep 10
  done
else
  name="pigeon-desktop-linux-$arch.AppImage"
  target="${CARGO_TARGET_DIR:?}/release"
  cat > "$work/bundle.json" <<JSON
{"bundle": {"active": true, "linux": {"appimage": {"files": {
  "/usr/bin/pigeon": "$target/pigeon",
  "/usr/bin/pigeon-web": "$root/apps/desktop/dist-web"
}}}}}
JSON
  # The packager reads the Mac-only menu bar feature as ours and wants a Linux
  # tray library for it. The app is already built, so hide it for this step.
  manifest="$root/apps/desktop/src-tauri/Cargo.toml"
  cp "$manifest" "$work/Cargo.toml"
  trap 'cp "$work/Cargo.toml" "$manifest"' EXIT
  sed 's/"tray-icon", //' "$work/Cargo.toml" > "$manifest"
  (cd "$root/apps/desktop" &&
    APPIMAGE_EXTRACT_AND_RUN=1 npx --yes @tauri-apps/cli@2.13.1 bundle --bundles appimage --config "$work/bundle.json")
  cp "$target"/bundle/appimage/*.AppImage "$out/$name"
fi
checksum "$name"
