# Notes for AI coding assistants

Read this before changing SAM Scheduler with an AI assistant. People contributing by hand: see [CONTRIBUTING.md](CONTRIBUTING.md), which this follows.

## Build and test

- The Rust toolchain is pinned in `rust-toolchain.toml`; rustup picks it up.
- Build what you change: `cargo build -p sam-scheduler` (the command line), `cargo build -p sam-desktop` (the app), `cargo build -p sam-server` (the shared server).
- Run the tests of the code you change, one file at a time: `cargo test -p <package> --test <file>`. A test build of the whole workspace is large and slow; avoid it.
- Server tests that need PostgreSQL read `SAM_TEST_DATABASE_URL` and skip themselves without it.

## The rules SAM keeps

- Every change to a workspace, a project or a saved record is a preview first, then a commit with the preview's approval code (printed as `approval_code`). A command that only writes a new file (an export other than export-xer, a backup) writes it at once and never overwrites; export-xer previews first. Keep that for anything new you add, including the agent connection's tools.
- Nothing overwrites an existing file. An export or report writes a new file, or refuses.
- An import keeps the original file's bytes. SAM never changes a file it reads.
- Messages are plain words that say what happened and what to do next.
- SAM connects only to addresses a person gives it. Don't add network calls; [PRIVACY.md](PRIVACY.md) lists where they are allowed and a test enforces it.
- Keep each file's line endings as they are (`git ls-files --eol`).

## Where things are

- `crates/engine`: the scheduling calculation. `crates/exchange`: reading and writing schedule files. `crates/commands`: every action, shared by the app, the command line and the agent connection. `crates/storage`: the workspace database. `crates/lan-client` and `apps/server`: the shared server. `apps/desktop`, `apps/cli`: the app and the command line.
- A calculation difference needs a small input file and the result you expected; see [docs/known-differences.md](docs/known-differences.md).
