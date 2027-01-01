# Contributing to SAM Scheduler

Thank you for helping. The most useful contributions, in order: a calculation difference report, a bug report, a small fix, a feature.

## Before you start

- Read the [Code of Conduct](CODE_OF_CONDUCT.md).
- Security problems go to the private route in [SECURITY.md](SECURITY.md), not to a public issue.

## Reporting a calculation difference

Use the "Calculation difference" issue template. Give: the smallest MPP, XER or XML that shows it, the setting that matters (for example the schedule option or calendar), the value you expected and the value SAM gave. One difference per report.

## Reporting a bug

Use the "Bug report" template: SAM version (Help > About), operating system, steps, what you expected, what happened.

## Building

- Rust 1.99.1, pinned in `rust-toolchain.toml`. rustup picks it up.
- Build: `cargo build --locked -p sam-scheduler -p sam-desktop`
- Compile check of the whole workspace: `cargo check --workspace --all-targets --locked`
- PostgreSQL 17 is only needed to run the shared server (`sam-server`).

More in [docs/building.md](docs/building.md) and [docs/architecture.md](docs/architecture.md).

## Making a change

1. Open an issue first for anything bigger than a small fix, so the approach is agreed before you write it.
2. Fork, then branch from `main`: `git switch -c fix/short-name`.
3. Keep a change to one concern. Match the surrounding code and wording. Write user-facing text in plain words.
4. A scheduling rule needs a reproducible case: the input, the settings that change its meaning, and the expected result.
5. Say in the pull request how you checked it. Run the tests for the area you touched. The pull request template lists what to confirm.
6. Open the pull request against `main`.

## Principles to build to

- Data integrity first: never overwrite an original file; every export is a new file; unsupported information is reported, not dropped.
- Unverified behavior is stated plainly in the docs, never implied.
- Every docs sentence matches what the code does.
- Contribute only code and artwork you wrote yourself or that is under a compatible license.

## Licensing of contributions

SAM Scheduler is GPL-3.0-only. By submitting a pull request you agree your contribution is licensed under the same terms. Add dependencies only with a compatible license and record them in THIRD-PARTY-NOTICES.md.
