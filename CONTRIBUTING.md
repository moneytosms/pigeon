# Contributing

Work from the repository root. Use rustup with the checked-in toolchain and a native C compiler (SQLite builds from source). CI targets Linux and macOS with Node.js 24.24.0 and pnpm 11.25.0.

```sh
pnpm install --frozen-lockfile --ignore-scripts
sh scripts/check.sh
```

For a shorter loop, run `cargo test -p pigeon-core --locked` or `pnpm test`. Use `cargo fmt --all` before submitting. New Rust packages belong under `crates/`. Keep one Cargo lockfile and one pnpm lockfile for the application workspace at the root. The Iroh experiment and native Tauri build each have a separate locked workspace. Review dependency changes, including transitive build scripts and native code; the pnpm install flag does not sandbox Rust builds.

## Review boundaries

- Include the failure case, not just the happy path. For example, demonstrate that a replayed message has no second effect and a denied request exposes no evidence.
- Treat messages, session metadata and provider output as untrusted data. Don't route them into a shell, evaluate them as markup or give a remote participant control over local tools.
- Keep ordinary chat independent of provider availability. Describe which actions need local approval and what happens when approval expires.
- Use synthetic fixtures and temporary directories. Don't post real transcripts, login state, invite secrets, database files or signing keys. Inspect staged changes before pushing.
- Distinguish local tests from multi-machine trials. For manual checks, record the OS, version, topology, expected result and observed failure without identifiers.
- Report security-sensitive findings privately to the maintainer rather than publishing details in an issue.

For documentation changes, check the [guide index](docs/README.md) and update [illustration sources and exports](docs/art/README.md) together. Treat the [v0.9 release checklist](docs/release-0.9.md) as evidence requirements, not claims of completion.

## Test a boundary

- CLI lifecycle: run `python3 -B scripts/tests/lean-cli.py target/debug/pigeon` after `cargo build --locked -p pigeon-cli`. It checks send, tail, restart, the terminal UI and the fake provider in a temporary home.
- Membership: run `cargo test --locked -p pigeon-admission`. Tests of the in-memory owner guard do not establish restart safety.
- Transport: run `cargo test --locked -p pigeon-net` for frame admission. For a separate direct and relay exercise on Linux, see the [Iroh instructions](spikes/iroh/README.md). This opt-in experiment opens loopback sockets. It runs in separate Linux and macOS jobs, not the main workspace checks. Run `sh scripts/check-loopback.sh` locally. See [field verification](docs/verification.md) for what remains unproven.
- Interface: exercise keyboard navigation and narrow windows in the browser demo. Don't report this as testing native IPC or real message delivery.
