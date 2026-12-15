#!/usr/bin/env bash
set -euo pipefail

echo "Building release binaries for Aurelion..."
cargo build --release -p aurelion-cli -p aurelion-desktop -p aurelion-daemon

DIST_DIR="${1:-dist}"
mkdir -p "$DIST_DIR"
cp target/release/aurelion "$DIST_DIR/"
cp target/release/aurelion-desktop "$DIST_DIR/"
cp target/release/aurelion-daemon "$DIST_DIR/"
echo "Packaged binaries in $DIST_DIR"
ls -lh "$DIST_DIR"
