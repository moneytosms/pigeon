# Pigeon 0.9: release gates

This is a build candidate, not a released version or a security assessment.
[Product scope](../SPEC.md) remains separate from verified behavior. The
[platform checklist](parity-checklist.md) defines the field acceptance tests.

| Gate | Evidence required before tagging v0.9.0 |
| --- | --- |
| Native desktop, CLI and TUI | Exact candidate packaged on supported platforms; install and first-launch smoke; two-human create, join, verify, send, confirm and leave. Record unsupported surfaces rather than treating a sample window as chat. |
| Browser relay and native relay | Retest click-through on two physical devices and independent networks via a relay approved by the tester. Confirm the configured relay is used and no direct path or personal hosting is required. Record host exit, expiry, rejected joins and lost receipt behavior. |
| Provider routes | Record owner-operated real authentication and exact tested versions, distinct from fake-CLI regression tests. For an enabled route, verify restricted tools, explicit disclosure, cancellation and that an existing worker is unchanged. Keep unverified routes off. |
| Remaining specification | Match the pinned revision against the original acceptance criteria, including revocation, expiration, retention, permissions and accessible setup. A local-only preview does not close a missing runtime milestone. |
| Launch site | Verify the landing page, guide, install links, playable captioned film and URLs under `/pigeon/`. The site artifact is marketing only; it does not include a relay, a hosted room or a provider. |

## Candidate packages

The **Package v0.9 candidates** workflow builds daemon candidates on Linux and
macOS and a separate Windows desktop preview. CI exercises Unix install, launch,
upgrade and removal in disposable state, checks Windows packaging separately,
and writes artifact SHA-256 sums. Do not count Windows preview packaging as daemon or room parity. It does not tag, sign or publish a GitHub Release. Download and
inspect the workflow results for the exact proposed revision; do not mistake
a branch build for validated distribution. No OS security control should be
disabled to install a candidate. Native archives do not include the Node
companion, browser relay, or provider hooks. Verify the [source setup for
agent chat](local-companion.md) independently.

Do not upload real room codes, credentials, workspaces, transcripts, device
identifiers or provider responses to CI. Keep a sanitized evidence record
with revisions, package hashes, platforms and which checks ran.

## GitHub Pages

The **Pigeon launch site** workflow renders the checked-in film source, tests
the finished artifact and uploads only `site/`. Enable **Settings → Pages →
Source → GitHub Actions** once. A reviewed `main` commit can deploy the site;
pull requests only render the artifact. Pages does not serve the room or
hold chat content. Verify the public URL before sharing it as live. A staged launch-film workflow is not field-trial evidence.

When the release gates are met, use the verified commit and exact artifacts
to create the `v0.9.0` release. In the notes, spell out which routes were tested,
package signing status, and any intentionally unavailable features.
