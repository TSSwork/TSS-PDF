#!/usr/bin/env bash
set -euo pipefail

# Build complete offline Linux x64 AppImage kit for TSS PDF v1.0.
# Bundles: tss-pdf binary, offline engines (when present in BUNDLE_BIN_DIR),
# dated ClamAV definitions (CLAMAV_DB_DIR), and EN/SI/TA Tesseract packs (TESSDATA_DIR).

VERSION="${1:-1.0.0}"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
APPDIR="$DIST_DIR/TSS-PDF.AppDir"

if [[ -n "${TSS_DESKTOP_FEATURES:-}" ]]; then
  cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml" -p tss-pdf
  cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml" -p tss-desktop --features "$TSS_DESKTOP_FEATURES"
else
  cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml" -p tss-pdf -p tss-desktop
fi

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/tss-pdf/clamav" "$APPDIR/usr/share/tss-pdf/tessdata"
cp "$ROOT_DIR/target/release/tss-pdf" "$APPDIR/usr/bin/tss-pdf"
cp "$ROOT_DIR/target/release/tss-pdf-desktop" "$APPDIR/usr/bin/tss-pdf-desktop"
chmod +x "$APPDIR/usr/bin/tss-pdf" "$APPDIR/usr/bin/tss-pdf-desktop"

if [[ -n "${CLAMAV_DB_DIR:-}" && -d "$CLAMAV_DB_DIR" ]]; then
  cp "$CLAMAV_DB_DIR"/*.c[vl]d "$APPDIR/usr/share/tss-pdf/clamav/" 2>/dev/null || true
fi

if [[ -n "${TESSDATA_DIR:-}" && -d "$TESSDATA_DIR" ]]; then
  for lang in eng sin tam; do
    if [[ -f "$TESSDATA_DIR/${lang}.traineddata" ]]; then
      cp "$TESSDATA_DIR/${lang}.traineddata" "$APPDIR/usr/share/tss-pdf/tessdata/"
    fi
  done
fi

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
export TSS_PDF_CLAMAV_DB="$HERE/usr/share/tss-pdf/clamav"
export TSS_PDF_TESSDATA_DIR="$HERE/usr/share/tss-pdf/tessdata"
exec "$HERE/usr/bin/tss-pdf-desktop" "$@"
EOF
chmod +x "$APPDIR/AppRun"

cat > "$APPDIR/tss-pdf.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=TSS PDF
Comment=Offline desktop PDF workspace (English, Sinhala, Tamil)
Exec=tss-pdf-desktop
Categories=Office;Utility;
EOF

OUT_FILE="$DIST_DIR/TSS-PDF-${VERSION}-linux-x86_64.AppImage"
if command -v appimagetool >/dev/null 2>&1; then
  ARCH=x86_64 appimagetool "$APPDIR" "$OUT_FILE"
  echo "Built AppImage: $OUT_FILE"
else
  TAR_FILE="$DIST_DIR/TSS-PDF-${VERSION}-linux-x86_64.tar.gz"
  tar -C "$DIST_DIR" -czf "$TAR_FILE" TSS-PDF.AppDir
  echo "Prepared AppDir at $APPDIR and archive $TAR_FILE (install appimagetool to assemble $OUT_FILE)"
fi
