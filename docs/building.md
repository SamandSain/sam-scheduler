# Building from source

## Prerequisites

- Rust 1.99.1. `rust-toolchain.toml` pins it; with [rustup](https://rustup.rs) the right toolchain installs itself the first time you build.
- Windows: the Microsoft C++ build tools (MSVC linker) and a Windows SDK.
- Optional: PostgreSQL 17, only to run the shared server (`sam-server`).
- Optional, for the installer: [WiX Toolset](https://wixtoolset.org) 6 (see `tools/build-msi.ps1`).

## Build

```powershell
git clone https://github.com/SamandSain/sam-scheduler.git
cd sam-scheduler
cargo build --locked --release -p sam-scheduler -p sam-desktop
```

Outputs:

| Program | Path |
|---|---|
| Desktop application | `target\release\sam-desktop.exe` |
| Command-line tool | `target\release\sam-scheduler.exe` |
| Shared server (optional) | build with `-p sam-server` |

`tools\cargo.ps1` is an optional wrapper that keeps the Cargo home, the build output and temporary files under `.local\` in the repository. Set `SAM_RUST_BIN` to a folder holding `cargo.exe` and `rustc.exe` to use a specific toolchain.

## Check and test

```powershell
cargo check --workspace --all-targets --locked    # compiles everything, including tests
cargo test --workspace --no-run --locked          # builds every test program without running it
cargo test -p sam-engine                          # run one crate's tests
```

A few tests need reference data that is not shipped in this repository; they are marked `#[ignore]` with the reason. Run them with `cargo test -- --ignored` only if you have your own reference data.

## Build the installer

```powershell
cargo build --locked --release -p sam-scheduler -p sam-desktop -p sam-server
.\tools\build-msi.ps1 -WixDll <path to wix.dll> -ReleaseDir target\release -Runtime <path to vcruntime140_1.dll> -Version 0.2.10 -Output SAM-Scheduler-0.2.10-x64.msi
```

## Build from source on a Mac

Install Rust with rustup (the toolchain version is pinned in `rust-toolchain.toml`) and Xcode's command line tools, then run `cargo build --release -p sam-desktop -p sam-scheduler`. The binaries are in `target/release`. The release app bundle is made by `macos/build-mac.sh` (App Info.plist, icon, ad-hoc signature, disk image).

## Other platforms

The workspace is portable Rust. Windows and macOS on Apple Silicon are built and checked today. Linux builds are a welcome contribution; see the roadmap in the README.
