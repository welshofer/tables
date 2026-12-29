#!/bin/bash
# Builds the fork's Canvas app. --personal always signs for this Mac only. --store puts the app for
# TestFlight together in target/store, where scripts/testflight.sh has it signed.
set -euo pipefail
cd "$(dirname "$0")/.."
name="Tables Canvas"
identifier=com.github.welshofer.tables.canvas.v4
minimum=27.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build=$version
features=personal
folder=dist
case "$*" in
  "") ;;
  --personal) unset SIGN_IDENTITY ;;
  --store)
    identifier=com.welshofer.tables
    # Each upload needs a higher number.
    build=$(git rev-list --count HEAD)
    features=personal,store
    folder=target/store
    # For the lines in crash reports.
    export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
    ;;
  *)
    echo "Usage: scripts/mac-app.sh [--personal | --store]" >&2
    exit 2
    ;;
esac
# Package the exact fork artifact even when Cargo uses a custom target directory.
export MACOSX_DEPLOYMENT_TARGET="$minimum"
executable=$(cargo build --release --locked \
  --features "$features" --bin tables --message-format=json-render-diagnostics |
  jq -er 'select(.reason == "compiler-artifact" and .target.name == "tables"
    and .executable != null and (.features | index("personal"))) | .executable')

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$folder/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$executable" "$app/Contents/MacOS/Tables"
if [ "$folder" = target/store ]; then
  cargo build --release --locked --features "$features" --bin tables-script
  helper="$(dirname "$executable")/tables-script"
  mkdir "$app/Contents/Helpers"
  cp "$helper" "$app/Contents/Helpers/"
  strip "$app/Contents/Helpers/tables-script"
  rm -rf "$folder/symbols"
  dsymutil "$executable" -o "$folder/symbols/$name.app.dSYM"
  dsymutil "$helper" -o "$folder/symbols/tables-script.dSYM"
fi
strip "$app/Contents/MacOS/Tables"

set="$work/icon.iconset"
mkdir "$set"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon.png --out "$set/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) assets/icon.png --out "$set/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$set" -o "$app/Contents/Resources/icon.icns"

# The light and dark icon that macOS 26 and later show. Older versions use icon.icns.
icon="$work/icon"
mkdir "$icon"
xcrun actool assets/Tables.icon --compile "$icon" --app-icon Tables --platform macosx \
  --minimum-deployment-target "$minimum" --output-partial-info-plist "$icon/info.plist" >&2
cp "$icon/Assets.car" "$app/Contents/Resources/Assets.car"
cp assets/Tables.sdef "$app/Contents/Resources/Tables.sdef"

# The About window shows them.
python3 scripts/licenses.py "$features" >"$work/licenses.txt"
textutil -convert rtf -inputencoding UTF-8 -font "Helvetica Neue" -fontsize 10 \
  "$work/licenses.txt" -output "$app/Contents/Resources/Credits.rtf"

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
  <key>CFBundleVersion</key><string>$build</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <!-- Only macOS encrypts, for HTTPS. -->
  <key>ITSAppUsesNonExemptEncryption</key><false/>
  <key>LSMinimumSystemVersion</key><string>$minimum</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleScriptEnabled</key><true/>
  <key>OSAScriptingDefinition</key><string>Tables.sdef</string>
  <key>CFBundleDocumentTypes</key>
  <array><dict>
    <key>CFBundleTypeName</key><string>Tables Canvas</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <key>LSHandlerRank</key><string>Owner</string>
    <key>LSItemContentTypes</key><array><string>com.github.welshofer.tables.canvas-document</string></array>
  </dict></array>
  <key>UTExportedTypeDeclarations</key>
  <array><dict>
    <key>UTTypeIdentifier</key><string>com.github.welshofer.tables.canvas-document</string>
    <key>UTTypeDescription</key><string>Tables Canvas</string>
    <key>UTTypeConformsTo</key><array><string>public.json</string></array>
    <key>UTTypeTagSpecification</key><dict>
      <key>public.filename-extension</key><array><string>tablescanvas</string></array>
      <key>public.mime-type</key><string>application/vnd.tables.canvas+json</string>
    </dict>
  </dict></array>
  <key>NSFileProviderDomainUsageDescription</key><string>Tables keeps your tables in the folder you choose there.</string>
</dict>
</plist>
PLIST
if [ "$folder" = target/store ]; then
  echo "Xcode signs $app."
elif [ -n "${SIGN_IDENTITY:-}" ]; then
  # Apple notarizes only apps with the hardened runtime and a timestamp.
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"
else
  codesign --force --sign - "$app"
fi
du -sh "$app"
