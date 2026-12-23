#!/bin/bash
# Builds dist/Tables.app on a Mac. It is signed for this machine only, unless SIGN_IDENTITY names a
# Developer ID certificate to sign it for everyone.
# --personal builds a separate, local-only app for macOS 27.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "$#" -eq 0 ]; then
  name=Tables
  identifier=app.tables
  minimum=13.0
  cargo build --release --locked
elif [ "$#" -eq 1 ] && [ "$1" = --personal ]; then
  name="Tables Local"
  identifier=com.github.welshofer.tables
  minimum=27.0
  unset SIGN_IDENTITY
  MACOSX_DEPLOYMENT_TARGET="$minimum" cargo build --release --locked --features personal
else
  echo "Usage: scripts/mac-app.sh [--personal]" >&2
  exit 2
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

app="dist/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/tables "$app/Contents/MacOS/Tables"
strip "$app/Contents/MacOS/Tables"

set=$(mktemp -d)/icon.iconset
mkdir "$set"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon.png --out "$set/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) assets/icon.png --out "$set/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$set" -o "$app/Contents/Resources/icon.icns"

# The light and dark icon that macOS 26 and later show. Older versions use icon.icns.
icon=$(mktemp -d)
xcrun actool assets/Tables.icon --compile "$icon" --app-icon Tables --platform macosx \
  --minimum-deployment-target "$minimum" --output-partial-info-plist "$icon/info.plist" >&2
cp "$icon/Assets.car" "$app/Contents/Resources/Assets.car"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$identifier</string>
  <key>CFBundleExecutable</key><string>Tables</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundleIconName</key><string>Tables</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$minimum</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSFileProviderDomainUsageDescription</key><string>Tables keeps your tables in the folder you choose there.</string>
</dict>
</plist>
PLIST
if [ -n "${SIGN_IDENTITY:-}" ]; then
  # Apple notarizes only apps with the hardened runtime and a timestamp.
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"
else
  codesign --force --sign - "$app"
fi
du -sh "$app"
