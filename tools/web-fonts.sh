#!/usr/bin/env bash
# Puts the open fonts for Chinese, Japanese and Korean into FOLDER/fonts, for the browser app: a browser draws these letters itself, but
# a PDF report needs their shapes. The app fetches one only when somebody uses its script (crates/ui-kit/src/font_faces.rs, `browser`).
#
#   tools/web-fonts.sh FOLDER
#
# They come from the Noto project (SIL Open Font License 1.1), one fixed version, checked by SHA-256, and are kept in
# ${SAM_FONT_CACHE:-$HOME/.cache/sam-web-fonts} for the next build.
set -euo pipefail
to="$1/fonts"; cache="${SAM_FONT_CACHE:-$HOME/.cache/sam-web-fonts}"; from="https://raw.githubusercontent.com/notofonts/noto-cjk/Sans2.004"
mkdir -p "$to" "$cache"
bring() { # NAME-IN-THE-APP PATH-THERE SHA-256
    if ! echo "$3  $cache/$1" | sha256sum -c --status 2>/dev/null; then
        curl -fsSL --retry 3 -o "$cache/$1.part" "$from/$2"
        echo "$3  $cache/$1.part" | sha256sum -c --status || { echo "$2 is not the file this version of SAM knows." >&2; exit 1; }
        mv "$cache/$1.part" "$cache/$1"
    fi
    cp "$cache/$1" "$to/$1"
}
bring NotoSansSC-faa6c9df.otf Sans/SubsetOTF/SC/NotoSansSC-Regular.otf faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9
bring NotoSansJP-dff723ba.otf Sans/SubsetOTF/JP/NotoSansJP-Regular.otf dff723ba59d57d136764a04b9b2d03205544f7cd785a711442d6d2d085ac5073
bring NotoSansKR-69975a0a.otf Sans/SubsetOTF/KR/NotoSansKR-Regular.otf 69975a0ac8472717870aefeab0a4d52739308d90856b9955313b2ad5e0148d68
bring OFL.txt LICENSE 6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2
