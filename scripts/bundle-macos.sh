#!/usr/bin/env bash
# Run from the repository root. Never replace an existing application.
set -euo pipefail
BIN="${1:-target/aarch64-apple-darwin/release/squirreldisk-offline}"
OUT="${2:-dist}"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
APP="$OUT/SquirrelDisk Offline.app"
ID=local.squirreldisk.offline
[[ "$(lipo -archs "$BIN")" == arm64 ]] || { echo "Expected an arm64 release binary" >&2; exit 1; }
mkdir -p "$OUT"
mkdir "$APP"
mkdir "$APP/Contents" "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/squirreldisk-offline"
cp assets/icon/SquirrelDisk.icns assets/fonts/LICENSE-Inter.txt LICENSE "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>SquirrelDisk Offline</string>
  <key>CFBundleDisplayName</key><string>SquirrelDisk Offline</string>
  <key>CFBundleIdentifier</key><string>$ID</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleExecutable</key><string>squirreldisk-offline</string>
  <key>CFBundleIconFile</key><string>SquirrelDisk</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHumanReadableCopyright</key><string>SquirrelDisk © Adileo Barone · AGPL-3.0-only · local offline modification</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist"
codesign --force --sign - --timestamp=none --identifier "$ID" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
echo "$APP"
