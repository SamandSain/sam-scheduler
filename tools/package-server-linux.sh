#!/usr/bin/env bash
# Builds sam-server in release mode and lays out the Linux server package:
#   sam-server-<version>-linux-x86_64.tar.zst  and  sam-server-<version>-linux-x86_64.tar.zst.sha256
# Run it on a Linux x86_64 computer that has the Rust toolchain (the version in rust-toolchain.toml), tar and zstd.
# The version is the workspace version in Cargo.toml.
#
#   tools/package-server-linux.sh [--no-web] [OUTPUT-FOLDER]
#
# OUTPUT-FOLDER defaults to ./dist. An existing package of the same name is never replaced.
# The package holds the program, the single-server service unit, the template unit for several servers on one computer,
# the settings file example, the guide for IT, the license and the third-party notices.
# When OUTPUT-FOLDER already holds sam-web-<version>.tar.zst (made by tools/package-web.sh) and its .sha256 file, the package
# also holds the browser app as web/ and a unit add-on, sam-server-web.conf, that sets SAM_WEB_DIR. --no-web leaves them out.
# Without that web package the server package is exactly as it was before.
#
# The program asks for the glibc of the computer that builds it, or a newer one. To make it start on older Linux systems too,
# install cargo-zigbuild and zig (pip install cargo-zigbuild) and name the oldest glibc: SAM_LINUX_GLIBC=2.28 tools/package-server-linux.sh
# 2.28 is right for Debian 10, Ubuntu 20.04, Red Hat Enterprise Linux 8 and everything newer.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
with_web=1
if [ "${1:-}" = "--no-web" ]; then
    with_web=0
    shift
fi
out="${1:-$root/dist}"

if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
    echo "This script builds the Linux x86_64 package; run it on a Linux x86_64 computer." >&2
    exit 1
fi
for tool in cargo tar zstd sha256sum; do
    command -v "$tool" >/dev/null 2>&1 || { echo "Missing tool: $tool" >&2; exit 1; }
done

# The workspace version: the first version = "..." line after [workspace.package].
version="$(awk '/^\[workspace.package\]/{found=1; next} found && /^version[[:space:]]*=/{gsub(/.*=[[:space:]]*"|".*/, ""); print; exit}' "$root/Cargo.toml")"
if ! printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$'; then
    echo "Could not read the workspace version from Cargo.toml (got '$version')." >&2
    exit 1
fi

name="sam-server-${version}-linux-x86_64"
package="$out/$name.tar.zst"
if [ -e "$package" ]; then
    echo "$package already exists; a release package is never replaced." >&2
    exit 1
fi

inputs=(
    "packaging/server/sam-server.service"
    "packaging/server/sam-server@.service"
    "packaging/server/server.conf.example"
    "docs/SERVER-SETUP.md"
    "LICENSE"
    "THIRD-PARTY-NOTICES.md"
)
for file in "${inputs[@]}"; do
    [ -s "$root/$file" ] || { echo "Missing package input: $file" >&2; exit 1; }
done

# The browser app, when its package is there and its checksum matches.
web_package="$out/sam-web-${version}.tar.zst"
web=0
if [ "$with_web" -eq 1 ] && [ -e "$web_package" ]; then
    [ -s "$web_package.sha256" ] || { echo "$web_package has no .sha256 file beside it; run tools/package-web.sh again or use --no-web." >&2; exit 1; }
    (cd "$out" && sha256sum --check --status "sam-web-${version}.tar.zst.sha256") || { echo "$web_package does not match its .sha256 file." >&2; exit 1; }
    web=1
fi

echo "Building sam-server $version (release)..."
target="${CARGO_TARGET_DIR:-$root/target}"
glibc="${SAM_LINUX_GLIBC:-}"
if [ -n "$glibc" ]; then
    printf '%s' "$glibc" | grep -Eq '^2\.[0-9]+$' || { echo "SAM_LINUX_GLIBC must be a glibc version such as 2.28 (got '$glibc')." >&2; exit 1; }
    command -v cargo-zigbuild >/dev/null 2>&1 || { echo "Missing tool: cargo-zigbuild (pip install cargo-zigbuild)" >&2; exit 1; }
    (cd "$root" && cargo zigbuild --release --locked -p sam-server --target "x86_64-unknown-linux-gnu.$glibc")
    binary="$target/x86_64-unknown-linux-gnu/release/sam-server"
else
    (cd "$root" && cargo build --release --locked -p sam-server)
    binary="$target/release/sam-server"
fi
[ -x "$binary" ] || { echo "The build did not make $binary." >&2; exit 1; }

mkdir -p "$out"
stage="$(mktemp -d "$out/.stage-XXXXXX")"
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
install -m 0755 "$binary" "$stage/$name/sam-server"
install -m 0644 "$root/packaging/server/sam-server.service" "$stage/$name/sam-server.service"
install -m 0644 "$root/packaging/server/sam-server@.service" "$stage/$name/sam-server@.service"
install -m 0644 "$root/packaging/server/server.conf.example" "$stage/$name/server.conf.example"
install -m 0644 "$root/docs/SERVER-SETUP.md" "$stage/$name/SERVER-SETUP.md"
install -m 0644 "$root/LICENSE" "$stage/$name/LICENSE"
install -m 0644 "$root/THIRD-PARTY-NOTICES.md" "$stage/$name/THIRD-PARTY-NOTICES.md"
if [ "$web" -eq 1 ]; then
    # The web package holds one folder, sam-web-<version>; it becomes web/ in this package.
    unpack="$(mktemp -d "$stage/.web-XXXXXX")"
    zstd -d -q -c "$web_package" | tar -C "$unpack" -xf -
    [ -s "$unpack/sam-web-${version}/index.html" ] || { echo "$web_package has no index.html." >&2; exit 1; }
    mv "$unpack/sam-web-${version}" "$stage/$name/web"
    rmdir "$unpack"
    install -m 0644 "$root/packaging/server/sam-server-web.conf" "$stage/$name/sam-server-web.conf"
fi

# A fixed order, owner and time, so the same inputs make the same archive.
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime='2000-01-01 00:00:00 UTC' \
    -C "$stage" -cf - "$name" | zstd -19 -q -o "$package.part"
mv "$package.part" "$package"
(cd "$out" && sha256sum "$name.tar.zst" > "$name.tar.zst.sha256")

echo "Wrote $package"
echo "Wrote $package.sha256"
cat "$package.sha256"
