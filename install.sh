#!/usr/bin/env sh
set -eu

REPO="Geervan/Andromeda"
VERSION="${ANDROMEDA_VERSION:-latest}"
SHARE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/andromeda/bin"
BIN_DIR="${ANDROMEDA_BIN_DIR:-$HOME/.local/bin}"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Darwin)
    case "$ARCH" in
      arm64|aarch64) ASSET="Andromeda-macos-arm64.tar.gz" ;;
      x86_64|amd64)  ASSET="Andromeda-macos-x64.tar.gz" ;;
      *) echo "Unsupported macOS architecture: $ARCH" >&2; exit 1 ;;
    esac
    ;;
  Linux)
    case "$ARCH" in
      x86_64|amd64) ASSET="Andromeda-linux-x64.tar.gz" ;;
      *) echo "Unsupported Linux architecture: $ARCH" >&2; exit 1 ;;
    esac
    ;;
  *)
    echo "Unsupported OS '$OS'. On Windows use install.ps1 in PowerShell." >&2
    exit 1
    ;;
esac

if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/$REPO/releases/latest/download/$ASSET"
else
  URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading Andromeda ($VERSION) from $URL..."
curl -fsSL "$URL" -o "$TMP_DIR/$ASSET"

mkdir -p "$SHARE_DIR" "$BIN_DIR"
tar -xzf "$TMP_DIR/$ASSET" -C "$SHARE_DIR"

for bin in andromeda andromed andromeda-desktop; do
  if [ -f "$SHARE_DIR/$bin" ]; then
    chmod +x "$SHARE_DIR/$bin"
    ln -sf "$SHARE_DIR/$bin" "$BIN_DIR/$bin"
  fi
done

echo ""
echo "Andromeda installed to $SHARE_DIR"
echo "  CLI symlinks : $BIN_DIR/andromeda"
echo "  MCP bundle   : $SHARE_DIR/andromeda-mcp.cjs"

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *)
    echo ""
    echo "Add $BIN_DIR to your PATH if not already present:"
    echo "  export PATH=\"$BIN_DIR:\$PATH\""
    ;;
esac

