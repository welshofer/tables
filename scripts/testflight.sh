#!/bin/bash
# Sends the app to TestFlight with the account that Xcode is signed in to. --check stops before that
# and leaves the package that would be sent in target/store/package.
set -euo pipefail
cd "$(dirname "$0")/.."
case "$*" in
  "") destination=upload ;;
  --check) destination=export ;;
  *)
    echo "Usage: scripts/testflight.sh [--check]" >&2
    exit 2
    ;;
esac
if [ "$destination" = upload ] && [ -n "$(git status --porcelain)" ]; then
  echo "Commit first. The build number counts commits." >&2
  exit 1
fi
# The installer gives the app to root. With a stricter umask nobody else could check its signature.
umask 022
scripts/mac-app.sh --store

out="$PWD/target/store"
archive="$out/Tables.xcarchive"
rm -rf "$archive" "$out/package"
xcodegen generate --quiet --spec store/project.yml --project "$out" --project-root .
xcodebuild -quiet -project "$out/Tables.xcodeproj" -scheme Tables -configuration Release \
  -destination generic/platform=macOS -derivedDataPath "$out/derived" -archivePath "$archive" \
  -allowProvisioningUpdates TABLES_ROOT="$PWD" archive
ditto "$out/Tables Canvas.app.dSYM" "$archive/dSYMs/Tables Canvas.app.dSYM"

app="$archive/Products/Applications/Tables Canvas.app"
codesign --verify --deep --strict "$app"
if nm -u "$app/Contents/MacOS/Tables" "$app/Contents/Helpers/tables-script" | grep ExecutionTimeLimit; then
  echo "Apple doesn’t take apps with private functions." >&2
  exit 1
fi

cp store/Upload.plist "$out/Export.plist"
plutil -replace destination -string "$destination" "$out/Export.plist"
xcodebuild -exportArchive -archivePath "$archive" -exportPath "$out/package" \
  -exportOptionsPlist "$out/Export.plist" -allowProvisioningUpdates
build=$(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist")
if [ "$destination" = upload ]; then
  echo "Sent build $build. App Store Connect shows it under TestFlight once Apple has processed it."
else
  echo "Build $build is in $out/package."
fi
