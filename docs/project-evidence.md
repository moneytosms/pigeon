# Check your project before replying

Run this locally from the Pigeon checkout, not from a message. Select a project you own and trust. No Pigeon worker, room or provider receives the output.

```sh
node scripts/project-evidence.mjs --project /absolute/path/to/your/repo
```

The result gives the observation time (Unix milliseconds) and one fact: whether the Git index differs from HEAD, ignoring submodules. **False does not mean the workspace is clean.** Unstaged edits and untracked files are deliberately outside the check. It cannot tell who made a change, whether it was pushed or what a worker is currently doing.

Add `--include-checks` to also read a previously recorded private Node test summary in that project (less than 15 minutes old). It does not run tests. The counts have their own timestamp and may predate subsequent edits. Pending combines skipped, cancelled and TODO tests. A missing or invalid requested record fails the whole check. Review the output yourself before choosing what to say.

Requirements: Node 24.2+, Linux or macOS with /usr/bin/git, canonical path (no links or trailing slash), private ownership and no group/world write access. Use an ordinary SHA-1 checkout with an initial commit, conventional ASCII branch name or detached HEAD and an index up to 16 MiB. Linked worktrees, shared object stores and some custom index layouts are unsupported. On exit 2, do not infer a clean project or passing tests.

Pigeon uses a temporary Git directory without project configuration, an isolated environment and a fixed, time-limited cached comparison. It does not print paths, object IDs, filenames or Git errors. Git still parses local repository metadata. This is not a sandbox for hostile repositories or protection against another process running as you. The CLI is intentionally separate from the browser and the agent bridge; never take its project argument from a peer.
