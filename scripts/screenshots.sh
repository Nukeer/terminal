#!/usr/bin/env bash
# screenshots.sh — regenerate the screenshots of docs/journeys/001-open-and-type.md from the
# real build (living-journey skill: a journey without a screenshot from the real build is
# fiction). Each scene runs `term` with a fixed shell, optional typed input, and
# `--capture`, which writes the window's own frame as a PNG once output has been quiet for
# 1.2 s.
#
# Usage: scripts/screenshots.sh            # builds term (release) and captures every scene
#        SKIP_BUILD=1 scripts/screenshots.sh
#        OUT=docs/journeys/img/001/linux scripts/screenshots.sh   # per-OS folder (CI)
#
# It opens real windows on the desktop, one at a time; do not type while it runs.
set -euo pipefail
cd "$(dirname "$0")/.."

OUT="${OUT:-docs/journeys/img/001}"
mkdir -p "$OUT"

case "${OSTYPE:-}" in
  msys*|cygwin*) WINDOWS=1 ;;
  *) WINDOWS=0 ;;
esac

if [[ "${SKIP_BUILD:-0}" != 1 ]]; then
  # Git Bash ships a coreutils `link` that shadows MSVC's linker: drop /usr/bin for cargo.
  if [[ $WINDOWS == 1 ]]; then
    PATH="$(tr ':' '\n' <<<"$PATH" | grep -vx '/usr/bin' | paste -sd: -)" cargo build --release -p term
  else
    cargo build --release -p term
  fi
fi
BIN=target/release/term
[[ $WINDOWS == 1 ]] && BIN=target/release/term.exe
[[ -x "$BIN" ]] || { echo "✗ $BIN not found" >&2; exit 1; }

# A fixed shell without user profile, so the pictures do not depend on who runs the script.
if [[ $WINDOWS == 1 ]]; then
  SHELL_CMD=(pwsh -NoLogo -NoProfile)
  ECHO_CMD='echo maestro-ok\r'
  STYLE_CMD='Write-Host "`e[1mbold`e[0m `e[3mitalic`e[0m `e[4munderline`e[0m `e[38;2;255;140;0mtruecolor`e[0m `e[42m bg `e[0m 中文 ┌─┬─┐ █▓▒░"\r'
else
  SHELL_CMD=(bash --norc --noprofile -i)
  # macOS bash 3.2 otherwise opens with a three-line "default shell is now zsh" notice.
  export BASH_SILENCE_DEPRECATION_WARNING=1
  ECHO_CMD='echo maestro-ok\r'
  STYLE_CMD="printf '\\\\e[1mbold\\\\e[0m \\\\e[3mitalic\\\\e[0m \\\\e[4munderline\\\\e[0m \\\\e[38;2;255;140;0mtruecolor\\\\e[0m \\\\e[42m bg \\\\e[0m 中文 ┌─┬─┐ █▓▒░\\\\n'\\r"
fi

# A config with an out-of-range value, for the notice-line scene.
# Repo-relative paths (not a temp dir) so the picture never shows the user name of whoever
# ran the script.
BAD_CONFIG=target/screenshots/bad/config.toml
EMPTY_CONFIG=target/screenshots/none/config.toml   # never created: defaults, no warning
mkdir -p "$(dirname "$BAD_CONFIG")"
rm -f "$EMPTY_CONFIG"
printf '[font]\nsize = 200\n' > "$BAD_CONFIG"
NO_CONFIG=(--config "$EMPTY_CONFIG")

scene() {
  local name="$1"; shift
  echo "· $name"
  "$BIN" "$@" --capture "$OUT/$name.png" --command "${SHELL_CMD[@]}"
}

scene 01-shell-ready   "${NO_CONFIG[@]}"
scene 02-command-output "${NO_CONFIG[@]}" --type "$ECHO_CMD"
scene 03-text-styles   "${NO_CONFIG[@]}" --type "$STYLE_CMD"
scene 04-config-notice --config "$BAD_CONFIG"

date -u +%Y-%m-%d > "$OUT/GENERATED"
echo "✓ screenshots in $OUT ($(cat "$OUT/GENERATED"))"
