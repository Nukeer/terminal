#!/usr/bin/env bash
# fetch-libghostty.sh — installs the pinned libghostty-vt (ADR 0001) under third_party/.
#
# Windows: official prebuilt zip. macOS and Linux: official source tarball built with Zig
# (the build needs the Zig version named in the tarball's build.zig.zon).
# Every download is checked against the SHA-256 published in the release's SHA256SUMS,
# and against the hash pinned below, so a changed upstream file is refused.
#
# Usage: scripts/fetch-libghostty.sh [windows|macos|linux]   (default: detected)
set -euo pipefail

VERSION="1.0.2"
BASE="https://release.files.ghostty.org/libghostty-vt/${VERSION}"
# Pinned from ${BASE}/SHA256SUMS on 2026-12-01.
SHA_WINDOWS_ZIP="f16ec4c167631e7feb24b9793d1f4b8e9b922e959c900dee984b111bb94a8fa8"
SHA_SRC_TARBALL="1dcafa8a3357f3a6bbf4f2696e61de611400c5469518716793dfffd35f008b3e"
SHA_DEPS_TARBALL="c56156dbea82fdf71f13bf0d704cdf4393b6a04208d7f9691e0d7f60c7f9ca4d"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST_BASE="$ROOT/third_party/libghostty-vt/$VERSION"

os="${1:-}"
if [[ -z "$os" ]]; then
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) os=windows ;;
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) echo "unsupported host: $(uname -s)" >&2; exit 1 ;;
  esac
fi

fetch() { # url sha256 dest
  local url="$1" sha="$2" dest="$3"
  if [[ ! -f "$dest" ]]; then
    curl -fsSL --retry 3 -o "$dest.part" "$url"
    mv "$dest.part" "$dest"
  fi
  echo "$sha  $dest" | sha256sum -c --quiet - || { rm -f "$dest"; echo "✗ checksum mismatch: $url" >&2; exit 1; }
}

mkdir -p "$DEST_BASE"
case "$os" in
  windows)
    dest="$DEST_BASE/x86_64-windows"
    zip="$DEST_BASE/ghostty-vt-$VERSION-x86_64-windows-gnu.zip"
    fetch "$BASE/ghostty-vt-$VERSION-x86_64-windows-gnu.zip" "$SHA_WINDOWS_ZIP" "$zip"
    rm -rf "$dest" && mkdir -p "$dest"
    unzip -q "$zip" -d "$dest"
    ;;
  macos|linux)
    command -v zig >/dev/null || { echo "✗ zig not on PATH (needed to build libghostty-vt on $os)" >&2; exit 1; }
    src="$DEST_BASE/libghostty-vt-$VERSION.tar.gz"
    deps="$DEST_BASE/libghostty-vt-$VERSION-deps.tar.gz"
    fetch "$BASE/libghostty-vt-$VERSION.tar.gz" "$SHA_SRC_TARBALL" "$src"
    fetch "$BASE/libghostty-vt-$VERSION-deps.tar.gz" "$SHA_DEPS_TARBALL" "$deps"
    work="$DEST_BASE/src" && rm -rf "$work" && mkdir -p "$work"
    tar -xzf "$src" -C "$work" --strip-components=1
    mkdir -p "$work/deps" && tar -xzf "$deps" -C "$work/deps" --strip-components=1
    dest="$DEST_BASE/$os" && rm -rf "$dest"
    (cd "$work" && ZIG_GLOBAL_CACHE_DIR="$work/.zig-cache-global" \
      zig build --prefix "$dest" --system "$work/deps" -Doptimize=ReleaseFast -Dcpu=baseline)
    ;;
  *) echo "usage: $0 [windows|macos|linux]" >&2; exit 2 ;;
esac
echo "✓ libghostty-vt $VERSION ready for $os under ${dest#$ROOT/}"
