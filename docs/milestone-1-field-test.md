# Milestone 1 field test (#20)

Start only after the exact installer candidates have passed CI. Use two devices on different networks, one desktop and one lean; a public Wi-Fi hotspot or independent mobile connection is suitable if allowed by its operator. Use a dedicated, non-sensitive workspace on each device. Every provider login must use its vendor's own UI on the device of its owner. No API keys, active workspaces, invite links, account IDs or transcripts go in a bug report.

## Install and talk

1. Check the archive against `SHA256SUMS`, install desktop on machine A and lean on B. Record the commit, OS and archive SHA-256.
2. Set two unmistakably different display names. From desktop, create a room, copy the invite link, and open it from lean. Before approving, verify the pending guest sees no messages. Approve; both names must appear.
3. Send a line each way, one using Shift+Enter and Unicode. Verify the desktop separates your messages from others'. Disconnect B, send another line from A, then reconnect B and verify there is one copy. Disconnect host and verify the documented behaviour. Test a declined invite and a used link.
4. Invite a third user as a browser guest using another network. Verify host approval and attribution. In a separate synthetic test record that the static server received no invite fragment. Remove the browser guest, then check they receive no new events and cannot send.

## Ask and trust

For Claude Code, Codex, OpenCode and Antigravity, use a new fictional project containing a unique fact that is not written in the room question. Use an independent throwaway vendor session to establish a detectable running/recent session. Do not resume it in Pigeon.

1. On the recipient, list the provider, sign-in readiness, and its sessions. Query the chosen session privately. Confirm the vendor history, checkout status and running process are unchanged; the room should see nothing.
2. Map that provider and directory to the room. From the other device, select the recipient in the mention picker and ask for the fictional fact. Before approval, the asker must not see the answer. Approve with a small edit, then verify only the edited answer appears, labelled as a Pigeon reply. Repeat for decline and cancel.
3. Confirm a quoted mention, pasted literal mention, and Pigeon reply do not create work. Trigger a harmless slow cancellation or use an unavailable provider; normal chat must still work.
4. For an adapter that proves containment, opt in to trust for this teammate and project. Ask again and verify one reply without owner action, one log entry, suppression after pause and no trust in a second project. A synthetic secret in the result must enter private review rather than get sent automatically.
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

For any failure, report the scenario, expected vs observed result and sanitized versions. Do not infer that this field trial passed from CI or fixture results.

For a machine-readable, redacted record, generate an empty form with
`node scripts/milestone-field.mjs --template > field-report.json`. Enter only
the fields defined in the form, then run
`node scripts/milestone-field.mjs --check field-report.json "$(git rev-parse HEAD)"`.
A complete form is an operator record, not automated proof; a reviewer still
needs to check the field trial before tagging.
