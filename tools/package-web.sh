#!/usr/bin/env bash
# Builds SAM's browser app (the desktop program compiled for the browser) and packs it:
#   sam-web-<version>.tar.zst  and  sam-web-<version>.tar.zst.sha256
# Run it on a Linux x86_64 computer that has the Rust toolchain (the version in rust-toolchain.toml), tar, zstd, python3 and node.
# The version is the workspace version in Cargo.toml.
#
#   tools/package-web.sh [OUTPUT-FOLDER]
#
# OUTPUT-FOLDER defaults to ./dist. An existing package of the same name is never replaced.
# The package holds one folder, sam-web-<version>, with index.html, the loading script, the .wasm file (compressed beside it as .br) and the stylesheet.
# tools/package-server-linux.sh adds this package to the server package as web/ when it finds it in the same folder.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/dist}"

if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
    echo "This script builds the browser package on Linux x86_64; run it on a Linux x86_64 computer." >&2
    exit 1
fi
for tool in cargo rustup tar zstd sha256sum python3 node; do
    command -v "$tool" >/dev/null 2>&1 || { echo "Missing tool: $tool" >&2; exit 1; }
done

# The workspace version: the first version = "..." line after [workspace.package].
version="$(awk '/^\[workspace.package\]/{found=1; next} found && /^version[[:space:]]*=/{gsub(/.*=[[:space:]]*"|".*/, ""); print; exit}' "$root/Cargo.toml")"
if ! printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$'; then
    echo "Could not read the workspace version from Cargo.toml (got '$version')." >&2
    exit 1
fi

# The browser build needs the wasm32 standard library, trunk, and wasm-bindgen-cli at exactly the version Cargo.lock pins.
if ! rustup target list --installed 2>/dev/null | grep -qx 'wasm32-unknown-unknown'; then
    echo "Missing the wasm32 target. Install it with: rustup target add wasm32-unknown-unknown" >&2
    exit 1
fi
wanted="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/.*= *"|".*/, ""); print; exit}' "$root/Cargo.lock")"
if [ -z "$wanted" ]; then
    echo "Could not read the wasm-bindgen version from Cargo.lock." >&2
    exit 1
fi
command -v trunk >/dev/null 2>&1 || { echo "Missing tool: trunk. Install it with: cargo install --locked trunk" >&2; exit 1; }
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
if [ "$have" != "$wanted" ]; then
    echo "wasm-bindgen-cli is '${have:-not installed}'; Cargo.lock pins $wanted. Install it with: cargo install --locked wasm-bindgen-cli --version $wanted" >&2
    exit 1
fi

name="sam-web-${version}"
package="$out/$name.tar.zst"
if [ -e "$package" ]; then
    echo "$package already exists; a release package is never replaced." >&2
    exit 1
fi

echo "Building the browser app $version (release)..."
# Built to be small (the profile is described in Cargo.toml): the first visit fetches it over the network.
(cd "$root/apps/desktop" && trunk build --release --cargo-profile tryout)
dist="$root/apps/desktop/dist"
[ -s "$dist/index.html" ] || { echo "The build did not make $dist/index.html." >&2; exit 1; }
wasm_count="$(find "$dist" -maxdepth 1 -name '*.wasm' | wc -l)"
if [ "$wasm_count" -ne 1 ]; then
    echo "Expected one .wasm file in $dist, found $wasm_count." >&2
    exit 1
fi

mkdir -p "$out"
stage="$(mktemp -d "$out/.stage-XXXXXX")"
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
cp -a "$dist/." "$stage/$name/"
# Trunk leaves an empty lock file in its output folder; it is not part of the app.
rm -f "$stage/$name/.trunk-lock"
bash "$root/tools/web-fonts.sh" "$stage/$name"
# A server gives out the page at / and everything else under /web/: the page is told so, or it looks for the words of a language beside itself.
sed -i '0,/<meta charset="utf-8" \/>/s//&\n  <base href="\/web\/" \/>/' "$stage/$name/index.html"
[ "$(grep -c '<base href="/web/" />' "$stage/$name/index.html")" = 1 ] || { echo "The page could not be told where its files are." >&2; exit 1; }
# What a person sees while the program loads: how far it is. And the program compressed ahead of time.
python3 -I "$root/tools/web-opening/apply.py" "$stage/$name"

# A fixed order, owner and time, so the same inputs make the same archive.
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime='2000-01-01 00:00:00 UTC' \
    -C "$stage" -cf - "$name" | zstd -19 -q -o "$package.part"
mv "$package.part" "$package"
(cd "$out" && sha256sum "$name.tar.zst" > "$name.tar.zst.sha256")

echo "Wrote $package"
echo "Wrote $package.sha256"
cat "$package.sha256"
