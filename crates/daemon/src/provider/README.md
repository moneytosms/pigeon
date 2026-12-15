# Owner-side Claude Code and Codex probes

The daemon invokes an installed vendor CLI using its standard, existing
subscription login. It does not read credential files, accept an API key,
or sign in on behalf of the user. Detection uses absolute owner-controlled
PATH entries and common native install locations. An unsupported login
method or unrecognized result is **unknown**, not ready.

Both adapters require owner review before running and again before sending.
Treat a provider turn as disclosure to the vendor. Use a project you own
and can share with that provider. This is not an OS sandbox for an
untrusted executable or managed policy. An administrator's managed Claude
settings can apply even in restricted mode. Do not enable a provider if
you cannot trust its installation and account policy.

* [Claude Code CLI](https://code.claude.com/docs/en/cli-reference):
  `auth status`, restricted print mode with no built-in tools, empty MCP
  configuration, user hooks disabled, no persistence and one turn.
  [Agent view](https://code.claude.com/docs/en/agent-view) exposes the
  session start time, not the most recent activity of an interactive session.
  A live process is required for a "running" label.
* [Codex app-server](https://developers.openai.com/codex/app-server/):
  `login status`, local stdio, current-account project-filtered
  `thread/list`, no resume or fork. Checks configuration and MCP list
  before creating an ephemeral empty-environment thread. Unsupported
  settings, instruction sources, unexpected tools and permission requests
  fail closed. The server sees only its own loaded threads, so a session
  active in another process may be shown as recent rather than running.

A project question sends up to five bounded source excerpts, not a path the
model can browse. Only selected source/document formats are considered.
Dotfiles, generated dependency directories, symlinks, hardlinks and lines
matching common secret patterns are skipped. This is a heuristic, **not**
a guarantee that excerpts are free of sensitive information.

A project question also sends a bounded Git summary of the same bound
project, read by the daemon itself (never a model-supplied path or
argument): branch name, ahead/behind counts when an upstream is set, counts
of staged, unstaged, untracked and conflicted files with up to 20
project-relative path labels, and the last 5 commit subjects (commits that
touched the project, for a subdirectory) with relative ages. It never
includes remote or upstream names, URLs, object IDs, diffs, file contents,
author identities or absolute paths. Labels with hidden or secret-looking
components and subjects or branch names matching the secret patterns are
withheld and only counted. Git runs as fixed argument vectors with no shell,
resolved from an owner-controlled absolute path, with an exact environment
(empty private HOME, no system or global config, no transports, no lazy
fetch, no replace objects, discovery stopped at the owner's home directory)
and `--no-optional-locks` plus command-line overrides that disable
fsmonitor, hooks, external diff, pagers and signature checks. Repository
config is treated as hostile: a repository whose config defines content
filters is reported as unknown, because `git status` would run them. Each
command has a time and output bound. Missing Git, a non-repository, a
repository that does not resolve to the bound directory, or any failure is
sent as `unknown`, which is not a clean project.

Session queries
send only status and timestamp metadata plus the question; they cannot
answer what was discussed. Vendor list output may contain titles and
previews; these are not emitted by the daemon or sent to inference.
The dashboard is private. Room questions must never select a session.

## Verification boundaries

* Offline Rust tests run the two real adapters against a synthetic CLI,
  in a child with a private HOME. They cover denied writes, ignored path
  escapes and credential markers, unchanged files, ephemeral requests,
  list/query separation, malformed approvals, cancellation and timeout.
  They require Python 3 and no account.
* Git evidence tests build temporary repositories (and skip if Git is
  absent): bounded labels and commits, a subdirectory project that never
  reports outside paths, repository config that would run fsmonitor, hooks,
  pagers, external diff, signing or credential helpers (marker files must not
  appear), a content filter that is refused, withheld secret subjects, a
  credential-bearing remote URL that never appears, and a non-repository.
* Linux probes in an empty HOME checked signed-out vendor binaries:
  Claude Code 2.1.346 (`auth status`, empty `agents --json --all`,
  restricted print rejected without login) and Codex 0.177.3
  (signed out, empty project-filtered list, ephemeral app-server startup
  with empty environments and no turn). These versions are observations,
  not a version lock.
* Still required: owner-operated, signed-in checks on Linux and macOS.
  Create a disposable project with a harmless unique fact. Check readiness,
  ask for the fact, try requesting a file change and an out-of-scope fact,
  and compare the project before and after. Query a session, confirm the
  original process and history are unchanged, then cancel a separate turn.
  Record only versions and outcomes. Never publish prompts, tokens, paths,
  member names, account details or transcripts.
