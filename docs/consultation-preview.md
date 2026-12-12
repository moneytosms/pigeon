# Review one local snapshot

The desktop demo and terminal offer a **private exercise** in owner approval.
They do not scan your chat, project files, provider sessions or running workers.
Enter check counts yourself or choose the fixed example. A local rule
evaluates only the counts displayed on the review card. It
does not use a model, consume provider quota, or send a reply to a room.

## Desktop

1. In the sample workspace, open **Settings** (Ctrl or Command + comma).
2. Under **My pigeon**, open **Try a private review**. Choose **Enter counts**
   or **Use example**. Review the source, observation time and totals before
   deciding. Each count is a nonnegative integer. Their sum cannot exceed 10,000.
3. Choose **Decline**, or **Approve once** to evaluate only those counts.
   Use **Cancel review** while it runs. Closing the exercise or Settings
   discards the review. Results expire after 60 seconds from request creation.
   **New review** always starts without a grant.

Typing a mention cannot start this flow. There is no approval inbox on a
public relay, no action on a peer's device, and no command field.

## Terminal

From the source checkout with Node.js 24:

```sh
node scripts/consult-preview.mjs
```

To use your own values instead, run `node scripts/consult-preview.mjs --counts 8 1 1`
with the passed, failed and pending totals in that order. Use an interactive
terminal, not a pipe. Review the counts and type `approve`, `decline` or `cancel`. A live
consultation is blocked: `node scripts/consult-preview.mjs --live` reports
that it is unavailable and exits with status 2.

## Review an actual Node test run (Linux and macOS)

From the Pigeon checkout, run this example in a directory you own that
is not writable by other users. Use Node 24. The reporter is opt-in and
runs **inside the test runner**, so use it only with a test suite you trust.

```sh
node --test --test-reporter=./scripts/consult-reporter.mjs apps/desktop/tests/consult.test.mjs
node scripts/consult-preview.mjs --recorded
```

The first command saves the final totals only. The second reads them in
the **same directory**. Check the timestamp, then type `approve`, `decline`
or `cancel`. No agent is started. A skipped, TODO or cancelled check counts
as unresolved, never as a pass. The test runner's own status, not the
reporter's success, determines whether the suite passed.

For another trusted project, point both commands at the absolute paths
of the two Pigeon scripts and select your own Node test file. Add
`.pigeon-checks-v1` to that project's ignore rules. The reporter creates
this private file once (mode 0600) and **never replaces it**. If creation
fails, do not use a previous record as evidence of the new run. Remove
the file yourself after review and before recording another run. It
stays on disk until you remove it; the reader rejects it after 15 minutes.

The summary stores a format version, a local directory identifier, a
random run ID, timestamp and three totals. No test names, output, source
code, paths or error messages are saved by this reporter. The reader
rejects links, changes during review, invalid permissions, over 256 bytes
or over 10,000 checks. It never searches for another source. Another
process running as you could fabricate a summary; this is not signed
worker evidence or proof that the current checkout passed.

After approval, the recorded-mode evaluator gets only three integers.
Its fixed WebAssembly function has no imports, memory, filesystem or
network access. If the evaluator is unavailable, recorded mode refuses
the request. This restricts only the numeric rule, **not** the Node
process, a provider, or an external worker. Manual and example reviews
continue to use the in-app rule. All results stay local.

## What this does not prove

A provider reporting an existing login is not a permission grant. This
exercise cannot inspect a worker or change its active history. No linked
provider is advertised as safe to run. M3 and M4 still require verified
confinement, a provider-linked source with freshness checks, a worker that
continues unchanged, and a separately authorized reply path.
