# Changelog

Notable changes to Pigeon. Versions follow [semantic versioning](https://semver.org/).
The release workflow publishes the entry whose heading matches the tag, so keep
one `## [x.y.z]` heading per release and write it for people installing Pigeon.

## [0.9.0]

First tagged build. It is a preview for small teams trying Pigeon together, not
a finished release: see [what still needs field evidence](https://github.com/moneytosms/pigeon/blob/main/docs/release-0.9.md).

### What you get

- **Desktop app and lean CLI/TUI** for Linux (x64, arm64) and macOS (Apple
  silicon, Intel), installed per user with `install.py` and verified by SHA-256.
  `pigeon update` (or `install.py upgrade`) fetches the newest release and does
  nothing if you are already on it. Each client shows a quiet hint when a new
  release is out; `PIGEON_UPDATE_CHECK=0` turns the once-a-day check off.
- **Named rooms over Iroh** with signed admission: create a room, share one
  invite, approve who joins, and chat with display names and delivery receipts.
- **Ask a teammate's Pigeon:** mention a teammate, their Pigeon drafts an answer
  from a project they chose, and they edit, approve or decline it.
- **Private dashboard** for your own Claude Code, Codex, OpenCode and Antigravity
  sessions, with private questions and cancellation. Every provider is
  approval-only.
- **Owner web view** of your own daemon on loopback, revoked when you stop it,
  and a browser guest page for invitees who don't install anything.

### Known limits

- Independent-network field trials and signed-in provider runs are still open
  (milestone 1 issues #3 to #20).
- No Windows package. The Windows desktop preview stays a CI artifact.
- Rooms deliver only while the host's daemon is running.
- Every release asset has a GitHub build provenance attestation. macOS
  executables are signed and notarized only if the Apple signing secrets were
  set for this build; Linux packages are verified by SHA-256 and attestation.
