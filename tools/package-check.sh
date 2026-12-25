#!/usr/bin/env bash
# Builds the schedule check for the browser (apps/check) as plain files for a web server:
#   sam-check-<version>/  index.html and what it loads, sam-check.js, sam-check_bg.wasm, lang/<code>.txt   packed as sam-check-<version>.tar.zst
# Run it on Linux x86_64 with the Rust toolchain of rust-toolchain.toml, its wasm32 target, wasm-bindgen at the version Cargo.lock
# pins, wasm-opt where there is one, tar and zstd. Usage: tools/package-check.sh [OUTPUT-FOLDER] (default ./dist)
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; out="${1:-$root/dist}"; mkdir -p "$out"; out="$(cd "$out" && pwd)"
version="$(awk '/^\[workspace.package\]/{found=1; next} found && /^version[[:space:]]*=/{gsub(/.*=[[:space:]]*"|".*/, ""); print; exit}' "$root/Cargo.toml")"
wanted="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/.*= *"|".*/, ""); print; exit}' "$root/Cargo.lock")"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
[ "$have" = "$wanted" ] || { echo "wasm-bindgen is '${have:-not installed}'; Cargo.lock pins $wanted." >&2; exit 1; }
name="sam-check-$version"; package="$out/$name.tar.zst"
[ ! -e "$package" ] || { echo "$package already exists; a release package is never replaced." >&2; exit 1; }
stage="$(mktemp -d "$out/.stage-XXXXXX")"; trap 'rm -rf "$stage"' EXIT
(cd "$root" && cargo build --release --locked --target wasm32-unknown-unknown -p sam-check --lib)
target="${CARGO_TARGET_DIR:-$root/target}/wasm32-unknown-unknown/release/sam_check.wasm"
mkdir -p "$stage/$name/lang"
wasm-bindgen --target web --no-typescript --out-name sam-check --out-dir "$stage/$name" "$target"
opt="$(command -v wasm-opt || find "${XDG_CACHE_HOME:-$HOME/.cache}/trunk" -name wasm-opt -type f 2>/dev/null | sort | tail -1 || true)"
if [ -n "$opt" ]; then "$opt" -Os --all-features -o "$stage/small.wasm" "$stage/$name/sam-check_bg.wasm" && mv "$stage/small.wasm" "$stage/$name/sam-check_bg.wasm"; fi
cp -r "$root"/apps/check/web/. "$stage/$name/"
# The example is the made-up community centre of examples/, one month into the work.
cp "$root/crates/commands/tests/fixtures/course-mgcc/MGCC update 1.xer" "$stage/$name/example.xer"
# Chinese, Japanese and Korean too: a page has fonts for them, unlike SAM's own window.
cp "$root"/crates/lang/lang/*.txt "$stage/$name/lang/"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime='2000-01-01 00:00:00 UTC' -C "$stage" -cf - "$name" | zstd -19 -q -o "$package.part"
mv "$package.part" "$package"; (cd "$out" && sha256sum "$name.tar.zst" | tee "$name.tar.zst.sha256")
ls -l "$stage/$name" | awk '{print $5, $9}'
