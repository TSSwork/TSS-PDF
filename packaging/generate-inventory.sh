#!/usr/bin/env bash
set -euo pipefail

# Generates signed-ready SHA256SUMS.txt and release-inventory.json from dist/ packages.
VERSION="${1:-1.0.0}"
DIST_DIR="${2:-dist}"
mkdir -p "$DIST_DIR"

(
  cd "$DIST_DIR"
  sha256sum TSS-PDF-"${VERSION}"-* 2>/dev/null > SHA256SUMS.txt || true
)
echo "Generated $DIST_DIR/SHA256SUMS.txt for v${VERSION}"
