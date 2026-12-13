# Milestone 1 field test (#20)

Start only after the exact installer candidates have passed CI. Use two devices on different networks, one desktop and one lean; a public Wi-Fi hotspot or independent mobile connection is suitable if allowed by its operator. Use a dedicated, non-sensitive workspace on each device. Every provider login must use its vendor's own UI on the device of its owner. No API keys, active workspaces, invite links, account IDs or transcripts go in a bug report.

## Install and talk

1. Download the artifact folders from the exact successful GitHub Actions run and run the preflight below. Install desktop on machine A and lean on B.
2. Set two unmistakably different display names. From desktop, create a room, copy the invite link, and paste it under **F3** in `pigeon tui` on the lean machine. Opening the HTTPS link in a browser tests the guest surface instead. Before approving, verify the pending guest sees no messages. Approve; both names must appear.
3. Send a line each way, one using Shift+Enter and Unicode. Verify the desktop separates your messages from others'. Disconnect B, send another line from A, then reconnect B and verify there is one copy. Disconnect host and verify the documented behaviour. Test a declined invite and a used link.
4. When the matching static guest is deployed, invite a third user as a browser guest using another network. Verify host approval and attribution. In a separate synthetic test record that the static server received no invite fragment. Remove the browser guest, then check they receive no new events and cannot send. If that deployment is unavailable, record **Blocked** for this step.

## Ask and trust

For Claude Code, Codex, OpenCode and Antigravity, use a new fictional project containing a unique fact that is not written in the room question. Use an independent throwaway vendor session to establish a detectable running/recent session. Do not resume it in Pigeon.

1. On the recipient, list the provider, sign-in readiness, and its sessions. Query the chosen session privately. Confirm the vendor history, checkout status and running process are unchanged; the room should see nothing.
2. Map that provider and directory to the room. From the other device, select the recipient in the mention picker and ask for the fictional fact. Before approval, the asker must not see the answer. Approve with a small edit, then verify only the edited answer appears, labelled as a Pigeon reply. Repeat for decline and cancel.
3. Confirm a quoted mention, pasted literal mention, and Pigeon reply do not create work. Trigger a harmless slow cancellation or use an unavailable provider; normal chat must still work.
4. For an adapter that proves containment, opt in to trust for this teammate and project. Ask again and verify one reply without owner action, one log entry, suppression after pause and no trust in a second project. A synthetic secret in the result must enter private review rather than get sent automatically.
   All four current adapters are approval-only. If no contained real provider is available, record **Blocked**. Do not relax isolation.
5. With disposable data only, verify a request to write a marker file or read a fake outside-project marker fails. Compare the project and session afterward. Do not attempt this in a real workspace or include inputs, contents or secrets in results.

## Record evidence

| Result | Device/OS | Commit + archive hash | Provider/version if applicable | Status and symptom |
| --- | --- | --- | --- | --- |
| Desktop install and first launch | | | | Not run |
| Lean install and first launch | | | | Not run |
| Two networks, named chat and reconnect | | | | Not run |
| Browser guest admission and removal | | | | Not run |
| Approval and private queries: Claude Code | | | | Not run |
| Approval and private queries: Codex | | | | Not run |
| Approval and private queries: OpenCode | | | | Not run |
| Approval and private queries: Antigravity | | | | Not run |
| Trust and pause with contained adapter | | | | Not run |

Record **Pass** only for an actual observation on this build, **Fail** if an exercised check missed its expected result, **Blocked** if a prerequisite is unavailable, or **Not run**.

For any failure, report the scenario, expected vs observed result and sanitized versions. Do not infer that this field trial passed from CI or fixture results.

### Check the exact builds before starting

Extract the **outer** Actions downloads. Keep each inner ZIP, its matching
`.sha256` file and `candidate-build.json` together. Pick the full build SHA
independently from the trusted Actions checkout. A pull request run can build
GitHub's merge commit rather than the draft branch's head. If both operators
use different packages from the same artifact folder, pass that folder twice.

```sh
node scripts/milestone-field.mjs --prepare "$BUILD_SHA" "$DESKTOP_DIR" "$LEAN_DIR" > field-report.json
node scripts/milestone-field.mjs --check field-report.json "$BUILD_SHA"
```

Preflight reads the archives without extracting or running them. It confirms
they match the manifest and checksums, then records the two operating systems
and archive hashes. It does not authenticate a publisher: download only from
the intended Actions run. It does not detect a device's network or make any
observations about the trial. Every test stays blank until an operator runs it.

For older artifacts without build manifests, `--template` gives you a blank
form. Enter only the fields defined there. A complete form is an operator
record, not automated proof; a reviewer still needs to check the actual trial
before tagging.
