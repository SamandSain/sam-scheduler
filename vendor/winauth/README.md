# winauth (SAM Scheduler vendored copy)

Origin: crates.io winauth 0.0.4 (Steffen Butzer, MIT/Apache-2.0), unpacked from the cargo registry. The published crate contains no separate LICENSE files; its Cargo.toml declares `MIT/Apache-2.0`.

SAM change (release 0.4.5): the dependency on `rand` 0.7 (which carries a GitHub Dependabot advisory, unsound with a custom logger) is replaced by `getrandom` 0.4, already in Cargo.lock. It only supplies the 8-byte NTLM client challenge and the 16-byte exported session key (`getrandom::fill`, an OS random source, as `thread_rng` was before). Nothing else in the crate is changed. Patched in through `[patch.crates-io]` in the root Cargo.toml.
