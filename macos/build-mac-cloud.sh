#!/bin/bash
# SAM Cloud for the Mac, after macos/build-mac.sh has made SAM Scheduler (it uses the same source and target folders).
# Usage: build-mac-cloud.sh VERSION [FOLDER]; FOLDER holds src/ and target/ (default ~/sam-build). Output: FOLDER/out-cloud/
set -e
. ~/.cargo/env
VER=${1:-0.5.11}; B=${2:-~/sam-build}; SRC=$B/src; OUT=$B/out-cloud; export CARGO_TARGET_DIR=$B/target
cd "$SRC"; nice -n 19 cargo build -j 4 --release --locked -p sam-cloud
rm -rf "$OUT"; mkdir -p "$OUT"; cd "$OUT"
APP="SAM Cloud.app"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$CARGO_TARGET_DIR/release/sam-cloud" "$APP/Contents/MacOS/SAM Cloud"
sips -s format png "$SRC/packaging/windows/sam-scheduler.ico" --out big.png >/dev/null; mkdir icon.iconset
for s in 16 32 64 128 256 512; do
  sips -z $s $s big.png --out icon.iconset/icon_${s}x${s}.png >/dev/null
  d=$((s*2)); [ $d -le 1024 ] && sips -z $d $d big.png --out icon.iconset/icon_${s}x${s}@2x.png >/dev/null || true
done
iconutil -c icns icon.iconset -o "$APP/Contents/Resources/SAMCloud.icns"
cat > "$APP/Contents/Info.plist" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.samandsain.samcloud</string>
<key>CFBundleName</key><string>SAM Cloud</string>
<key>CFBundleDisplayName</key><string>SAM Cloud</string>
<key>CFBundleExecutable</key><string>SAM Cloud</string>
<key>CFBundleIconFile</key><string>SAMCloud</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VER</string>
<key>CFBundleVersion</key><string>$VER</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSHumanReadableCopyright</key><string>Sam&amp;Sain Software, GPL-3.0</string>
</dict></plist>
PL
codesign --force --deep -s - "$APP"; codesign --verify --deep --strict "$APP"
mkdir dmg; cp -R "$APP" dmg/; ln -s /Applications dmg/Applications
DMG="SAM-Cloud-$VER-macos-arm64.dmg"
# Apple's tool sometimes guesses the size of the image too small and says that the disk is full: then it gets a size.
hdiutil create -volname "SAM Cloud $VER" -srcfolder dmg -ov -format UDZO "$DMG" >/dev/null || hdiutil create -size 200m -fs HFS+ -volname "SAM Cloud $VER" -srcfolder dmg -ov -format UDZO "$DMG" >/dev/null
hdiutil verify "$DMG" >/dev/null 2>&1 && echo "image ok"; ls -l "$DMG"; shasum -a 256 "$DMG"
