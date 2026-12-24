#!/usr/bin/env bash
set -euo pipefail

# Build complete offline Apple Silicon macOS .app and .dmg kit for TSS PDF v1.0.
# Supports Developer ID signing, notarization, and ticket stapling when credentials are set.

VERSION="${1:-1.0.0}"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
APP_BUNDLE="$DIST_DIR/TSS PDF.app"

cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml" -p tss-pdf -p tss-desktop

rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources/clamav" "$APP_BUNDLE/Contents/Resources/tessdata"
cp "$ROOT_DIR/target/release/tss-pdf" "$APP_BUNDLE/Contents/MacOS/tss-pdf"
cp "$ROOT_DIR/target/release/tss-pdf-desktop" "$APP_BUNDLE/Contents/MacOS/tss-pdf-desktop"

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>TSS PDF</string>
  <key>CFBundleIdentifier</key><string>org.tsswork.tss-pdf</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleExecutable</key><string>tss-pdf-desktop</string>
  <key>CFBundlePackageType</key><string>APPL</string>
</dict>
</plist>
EOF

DMG_OUT="$DIST_DIR/TSS-PDF-${VERSION}-macos-arm64.dmg"
if [[ "$(uname -s)" == "Darwin" ]]; then
  if [[ -n "${APPLE_DEVELOPER_ID:-}" ]]; then
    codesign --force --options runtime --deep --sign "$APPLE_DEVELOPER_ID" "$APP_BUNDLE"
  fi
  hdiutil create -volname "TSS PDF ${VERSION}" -srcfolder "$APP_BUNDLE" -ov -format UDZO "$DMG_OUT"
  if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
    xcrun notarytool submit "$DMG_OUT" --keychain-profile "$APPLE_NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG_OUT"
  fi
  echo "Built macOS DMG: $DMG_OUT"
else
  echo "Prepared macOS bundle layout at $APP_BUNDLE (run on macOS to package $DMG_OUT)"
fi
