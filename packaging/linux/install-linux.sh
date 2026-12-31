#!/usr/bin/env bash
set -euo pipefail

# Portable Linux installer for yub4-tify.
# Installs the release binary, desktop launcher, and icon into standard XDG user directories.
#
# Usage:
#   ./packaging/linux/install-linux.sh             # Install to app menu & ~/.local/bin
#   ./packaging/linux/install-linux.sh --desktop   # Also add a Desktop shortcut
#   ./packaging/linux/install-linux.sh --uninstall # Remove installed files

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN_SRC="$REPO_ROOT/target/release/yub4-tify"
DESKTOP_SRC="$REPO_ROOT/packaging/linux/yub4-tify.desktop"
ICON_SRC="$REPO_ROOT/assets/logo-256.png"

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA_DIR/applications"
ICON_DIR="$DATA_DIR/icons/hicolor/256x256/apps"
DESKTOP_DIR="$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")"

if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$BIN_DIR/yub4-tify" "$APP_DIR/yub4-tify.desktop" "$ICON_DIR/yub4-tify.png" "$DESKTOP_DIR/yub4-tify.desktop"
  echo "Removed yub4-tify from $BIN_DIR, $APP_DIR, and $ICON_DIR."
  exit 0
fi

if [ ! -x "$BIN_SRC" ]; then
  echo "Building yub4-tify in release mode..."
  (cd "$REPO_ROOT" && cargo build --locked --release -p mystify)
fi

install -Dm755 "$BIN_SRC" "$BIN_DIR/yub4-tify"
install -Dm644 "$DESKTOP_SRC" "$APP_DIR/yub4-tify.desktop"
if [ -f "$ICON_SRC" ]; then
  install -Dm644 "$ICON_SRC" "$ICON_DIR/yub4-tify.png"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" 2>/dev/null || true
fi

echo "Installed binary:   $BIN_DIR/yub4-tify"
echo "Installed launcher: $APP_DIR/yub4-tify.desktop"
echo "Installed icon:     $ICON_DIR/yub4-tify.png"

if [ "${1:-}" = "--desktop" ] && [ -d "$DESKTOP_DIR" ]; then
  install -Dm755 "$APP_DIR/yub4-tify.desktop" "$DESKTOP_DIR/yub4-tify.desktop"
  if command -v gio >/dev/null 2>&1; then
    gio set "$DESKTOP_DIR/yub4-tify.desktop" metadata::trusted true 2>/dev/null || true
  fi
  echo "Added Desktop shortcut: $DESKTOP_DIR/yub4-tify.desktop"
fi
