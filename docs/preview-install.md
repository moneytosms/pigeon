# Native preview installation checks

The [Desktop previews workflow](../.github/workflows/native-preview.yml) tests the same
Tauri binaries that it compiles. No upload, signing identity, public endpoint,
background service or system-wide installation is part of this workflow.
Use disposable CI runners with the build prerequisites, not a personal
machine. These are developer packaging checks, **not release installers**.

| Runner | Temporary install | What runs after the SHA-256 comparison |
| --- | --- | --- |
| Ubuntu 24.04 | A Debian preview package unpacked with a private root, package database and log | Snapshot validation through a real CLI pipe, then two installed paired windows on a private Xvfb display; package purged. |
| macOS 15 | A zipped app bundle with the carrier icon, extracted by `ditto` under a temporary Applications directory | Native snapshot validator with the actual CLI, no graphical window; bundle removed. |
| Windows Server 2025 | Inno Setup 6 user-only setup under a fresh temporary directory, with no shell shortcuts or uninstall registry entry | The installed executable must reject an unsupported flag before opening WebView2. The generated uninstaller then removes it. This checks startup guards and removal, not a WebView2 chat session. |

The Linux smoke package deliberately retains the build user's ownership so
it can be unpacked and removed without privilege. It is not for distribution.
It tests package extraction, resources and removal, not dependency resolution
on a clean PC. The runner already has WebKitGTK and GTK installed. Neither
the test host nor the command-line prompts grant permission to use a real
relay or another person's device.

## Evidence by revision

The [three-OS preview run](https://github.com/moneytosms/pigeon/actions/runs/48985498972) for [5c9becb](https://github.com/moneytosms/pigeon/commit/5c9becbfc3c95ac34766729340ef6049ed4f8123) passed on disposable runners. The [Linux job](https://github.com/moneytosms/pigeon/actions/runs/48985498972/job/150667895766) exercised paired windows. The [macOS job](https://github.com/moneytosms/pigeon/actions/runs/48985498972/job/150667895970) used a headless pipe, and [Windows](https://github.com/moneytosms/pigeon/actions/runs/48985498972/job/150667895896) exercised the sample only. This predates the [volatile Windows pairing path](windows-pairing.md). Rerun the current workflow on the exact candidate before using any of these results to describe it.

## Reproduce

Run `python3 -B scripts/tests/test_preview_install.py` for fixture checks
on Linux or macOS, or use `python -B` on Windows. The fixture uses an inert
system program on Debian, **not the Pigeon binary**. For the full installed
application check, use the matching OS step in the workflow after the locked
build. Only pass a trusted binary from your own build.

An installed program and two profiles on one machine do not prove
cross-network delivery. For an independent-device run, follow the
[consent and evidence checklist](verification.md#field-trial-pending-not-run-by-ci).
The two native devices must each use an approved route, not an invite from
the browser transport. Verify both pins out of band. Decline first, retry
with a fresh invitation, then check messages in both directions, host loss,
and stale-invite rejection. Record only version, OS and outcomes, never
pins, room links, addresses, provider state or chat bodies.

Before shipping, require release builds, signed packages, notarization where
applicable, installation and upgrade/rollback tests on clean machines,
a WebView2 and WKWebView graphical check, and the real cross-network trial.
