# Let a teammate ask your Pigeon

This is the local **draft** path for the owner bridge. It is separate from
the offline sample review. A mention does not run code. You choose whether
to send the reviewed question to Codex and whether to share its answer.

For example, a teammate asks “@Mira is the test suite green?” Mira can
supply the counts from her last run and approve the question. Her Codex can
draft a reply based on those numbers. Without evidence it cannot know the
test result. It has no working tree, worker history or ability to run tests.
Counts are entered by the owner, not independently verified.

## Owner setup (Linux and macOS, Node 24)

Use a trusted native OpenAI Codex binary. The explicitly supported CLI
contracts are **0.170.0** and **0.172.0-alpha.2**. A shell script, npm shim,
symlink or executable writable by other accounts is not accepted. Use the
absolute path to the actual vendor binary named `codex`. This check is not
a signature or provenance check. Don't run a binary supplied by a teammate.

Create a dedicated empty profile once. Leave your working Codex profile alone:

```sh
CODEX=/absolute/path/to/codex
"$CODEX" --version
mkdir -m 700 "$HOME/.pigeon-codex"
CODEX_HOME="$HOME/.pigeon-codex" "$CODEX" login
CODEX_HOME="$HOME/.pigeon-codex" "$CODEX" login status
```

Use the ChatGPT sign-in option. Do not copy credentials or set up an API key.
The bridge calculates this path itself. Keep this profile free of custom
config, hooks, instructions and skills. Only Codex's built-in system skills
directory is tolerated. Pigeon does not open token files or request account
details. To disconnect, stop the bridge and use
`CODEX_HOME="$HOME/.pigeon-codex" "$CODEX" logout`.

## What leaves your machine

The owner approves a question (up to 1,000 UTF-8 bytes) and optionally three
integers: passed, failed and skipped, each 0 to 999999. This is real provider
usage and can consume your plan quota. Treat questions as untrusted. Decline and ask for a new question if it contains
anything you would not send to the provider. Only the reviewed fields are added to the fixed
instructions. No conversation log, path, credentials, message metadata or
worker transcript is inserted by Pigeon. Codex still handles its own login,
network traffic and local state. An ephemeral thread is not a guarantee of
zero provider retention.

The process uses a private empty working directory, minimal environment
and one stdio connection. Before sending the question it requires a matching
version and ChatGPT login, disabled search, hooks, plugins, apps, browser,
shell and multi-agent features, no MCP servers, no instruction sources or
workspace roots, an ephemeral OpenAI thread, read-only sandbox without
network access for tools, and an explicitly **empty environment selection**.
That last check matters: a read-only sandbox alone can still expose files.
An empty selection is also sent on the turn. The runner refuses server
requests, unexpected item types, oversized output, cancellation or timeout.
It returns at most one answer, never approves tools and never sends the reply
to a peer itself. This depends on the trusted CLI honoring its protocol, not
an independent OS sandbox around the entire vendor process.

The [official app-server protocol](https://developers.openai.com/codex/app-server/)
and the version-specific CLI schemas are the reference. To inspect the
contract use `codex app-server --help`, then
`codex app-server generate-json-schema --experimental --out /path/to/empty-directory`.
Check ThreadStartParams, ThreadStartResponse and TurnStartParams. A missing
or null environment selection is not equivalent to an empty array.

## Verification and limits

Run `node --test scripts/tests/pigeon-provider-run.test.mjs` with a C compiler.
The native fixture checks subprocess framing, one draft, mismatched environment,
approval attempts, file-change events, cancellation and invalid input. It does
not sign in, contact a model or establish a successful authenticated answer.
For a live owner check use only a harmless question, review the draft privately,
cancel once, then approve a second draft and explicitly share it. If checks fail,
verify the exact version, profile permissions and login status. Do not relax
isolation or point this at your everyday worker profile.

Existing-worker discovery is not enabled here. A future opt-in picker should
use only a provider-supported metadata-only listing, never resume a worker,
avoid previews or transcript reads, and present a bounded summary for owner
approval. If the provider cannot supply that boundary, keep manual evidence.
