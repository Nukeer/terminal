#!/usr/bin/env bash
# fetch-libghostty.sh — builds the pinned libghostty-vt (ADR 0001) under third_party/.
#
# Every OS builds the official source tarball with Zig, so the static library matches the
# Rust target's ABI. (The official prebuilt Windows zip is GNU ABI; its static lib is
# rejected by MSVC's link.exe with LNK1143 — found in cycle 001 T1.)
# Both tarballs are checked against SHA-256 values pinned from the release's SHA256SUMS,
# so a changed upstream file is refused.
#
# Needs: zig 0.17.x on PATH (minimum_zig_version of libghostty-vt 1.0.2), or ZIG=<path>.
# Windows also needs the Visual Studio C++ Build Tools (MSVC libs and Windows SDK).
#
# Usage: scripts/fetch-libghostty.sh [windows|macos|linux]   (default: detected)
set -euo pipefail

VERSION="1.0.2"
BASE="https://release.files.ghostty.org/libghostty-vt/${VERSION}"
# Pinned from ${BASE}/SHA256SUMS on 2026-12-01.
SHA_SRC_TARBALL="1dcafa8a3357f3a6bbf4f2696e61de611400c5469518716793dfffd35f008b3e"
SHA_DEPS_TARBALL="c56156dbea82fdf71f13bf0d704cdf4393b6a04208d7f9691e0d7f60c7f9ca4d"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST_BASE="$ROOT/third_party/libghostty-vt/$VERSION"
ZIG="${ZIG:-zig}"

os="${1:-}"
if [[ -z "$os" ]]; then
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) os=windows ;;
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) echo "unsupported host: $(uname -s)" >&2; exit 1 ;;
  esac
fi
case "$os" in
  windows) platform=x86_64-windows-msvc; target_flag=(-Dtarget=x86_64-windows-msvc) ;;
  macos)   platform=macos; target_flag=() ;;
  linux)   platform=linux; target_flag=() ;;
  *) echo "usage: $0 [windows|macos|linux]" >&2; exit 2 ;;
esac
dest="$DEST_BASE/$platform"

if [[ -d "$dest/lib" ]]; then
  echo "✓ libghostty-vt $VERSION already built for $os under ${dest#"$ROOT"/}"
  exit 0
fi

command -v "$ZIG" >/dev/null || { echo "✗ zig not found (set ZIG=<path> or put zig 0.17.x on PATH)" >&2; exit 1; }
zig_version="$("$ZIG" version)"
[[ "$zig_version" == 0.17.* ]] || { echo "✗ zig $zig_version found; libghostty-vt $VERSION needs 0.17.x" >&2; exit 1; }

# sha256sum on Linux and Git Bash; shasum on macOS.
sha256_check() {
  if command -v sha256sum >/dev/null; then sha256sum -c --quiet -; else shasum -a 256 -c --quiet -; fi
}

fetch() { # url sha256 dest
  local url="$1" sha="$2" file="$3"
  if [[ ! -f "$file" ]]; then
    curl -fsSL --retry 3 -o "$file.part" "$url"
    mv "$file.part" "$file"
  fi
  echo "$sha  $file" | sha256_check || { rm -f "$file"; echo "✗ checksum mismatch: $url" >&2; exit 1; }
}

mkdir -p "$DEST_BASE"
src="$DEST_BASE/libghostty-vt-$VERSION.tar.gz"
deps="$DEST_BASE/libghostty-vt-$VERSION-deps.tar.gz"
fetch "$BASE/libghostty-vt-$VERSION.tar.gz" "$SHA_SRC_TARBALL" "$src"
fetch "$BASE/libghostty-vt-$VERSION-deps.tar.gz" "$SHA_DEPS_TARBALL" "$deps"

work="$DEST_BASE/src"
rm -rf "$work" && mkdir -p "$work/deps"
tar -xzf "$src" -C "$work" --strip-components=1
tar -xzf "$deps" -C "$work/deps" --strip-components=1

(cd "$work" && ZIG_GLOBAL_CACHE_DIR="$work/.zig-cache-global" \
  "$ZIG" build --prefix "$dest" --system "$work/deps" \
    -Doptimize=ReleaseFast -Dcpu=baseline ${target_flag[@]+"${target_flag[@]}"})
echo "✓ libghostty-vt $VERSION built for $os under ${dest#"$ROOT"/}"
