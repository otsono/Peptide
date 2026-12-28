#!/usr/bin/env bash
# Build Peptide as a double-clickable macOS .app bundle.
#
# Peptide is now the whole product — a single binary that bundles the engine
# harness (webview UI + bytecode patcher), the in-process SSF2 → Fraymakers
# converter. No sidecar binaries.
#
# Usage:
#   ./make-app.sh            build + assemble build/Peptide.app + launch it
#   ./make-app.sh --no-open  build + assemble only (for packaging / CI)
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
cd "$ROOT"

OPEN_AFTER=1
[ "${1:-}" = "--no-open" ] && OPEN_AFTER=0

APP_NAME="Peptide"
BIN="peptide"

# Version for the bundle plist. release.sh sets PEPTIDE_VERSION; otherwise fall
# back to the package version in Cargo.toml so a standalone build still reports
# something truthful.
VERSION="${PEPTIDE_VERSION:-$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1)}"
VERSION="${VERSION:-1.0}"

echo "==> Building release binary ($BIN) v$VERSION…"
cargo build --release -p peptide --bin peptide --features release

APP="build/$APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

# ---- Info.plist ----
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>com.peptide.app</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>$BIN</string>
  <key>CFBundleIconFile</key><string>peptide</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>Peptide link</string>
      <key>CFBundleURLSchemes</key><array><string>peptide</string></array>
    </dict>
  </array>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Fraymakers Project</string>
      <key>CFBundleTypeExtensions</key><array><string>fraytools</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Alternate</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>SSF2 Character</string>
      <key>CFBundleTypeExtensions</key><array><string>ssf</string></array>
      <key>CFBundleTypeRole</key><string>Viewer</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>SSF2 Package</string>
      <key>CFBundleTypeExtensions</key><array><string>swf</string></array>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
    </dict>
  </array>
</dict>
</plist>
PLIST

# ---- the icon (assets/icon, made by tools/make-icons.sh) ----
cp assets/icon/peptide.icns "$APP/Contents/Resources/peptide.icns"

# ---- the single peptide binary is the bundle executable ----
cp "build/release/$BIN" "$APP/Contents/MacOS/$BIN"
chmod +x "$APP/Contents/MacOS/$BIN"

# ---- runtime asset files (NOT embedded in the binary — read from disk) ----
# peptide resolves these via asset_candidate_paths and the converter via candidate_paths;
# both check a `data/` subfolder next to the binary first. Stage everything into
# Contents/MacOS/data/ so a packaged app finds it.
DATA="$APP/Contents/MacOS/data"
mkdir -p "$DATA/mappings" "$DATA/runtime"
cp commands.hsx hooks.jsonc match_settings.conf src/peptide_overlay.html "$DATA/"
cp -R src/ui "$DATA/ui"
cp -R crates/ssf2-converter/mappings/. "$DATA/mappings/"
# the converter's runtime, which every converted script carries a part of
cp -R crates/ssf2-converter/runtime/. "$DATA/runtime/"
# the injections that come with Peptide
mkdir -p "$DATA/injections"
cp -R injections/built-in "$DATA/injections/"

# ---- ad-hoc codesign so Gatekeeper lets a local build run (WKWebView needs it) ----
echo "==> Ad-hoc codesigning…"
codesign --force --deep --sign - "$APP" 2>/dev/null || true

echo "==> Done: $APP"
[ "$OPEN_AFTER" = "1" ] && open "$APP" 2>/dev/null || true
echo "    (launch with: open \"$APP\")"
echo "Build complete."
