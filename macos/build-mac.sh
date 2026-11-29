#!/bin/bash
# Re-runnable on the Mac: ~/sam-build/src holds the public tree (no target/.git). Output: ~/sam-build/out/
set -e
. ~/.cargo/env
VER=${1:-0.2.10}
B=~/sam-build; SRC=$B/src; OUT=$B/out
export CARGO_TARGET_DIR=$B/target
cd $SRC
cargo build --release -p sam-desktop -p sam-scheduler
rm -rf $OUT; mkdir -p $OUT; cd $OUT
APP="SAM Scheduler.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
DESK=$(ls $CARGO_TARGET_DIR/release | grep -E '^sam-desktop$|^sam-scheduler-desktop$' | head -1)
cp $CARGO_TARGET_DIR/release/$DESK "$APP/Contents/MacOS/SAM Scheduler"
cp $CARGO_TARGET_DIR/release/sam-scheduler "$APP/Contents/MacOS/sam-scheduler"
# icon: largest image in the tree's .ico, resized to the iconset sizes
sips -s format png $SRC/packaging/windows/sam-scheduler.ico --out big.png >/dev/null
mkdir icon.iconset
for s in 16 32 64 128 256 512; do
  sips -z $s $s big.png --out icon.iconset/icon_${s}x${s}.png >/dev/null
  d=$((s*2)); [ $d -le 1024 ] && sips -z $d $d big.png --out icon.iconset/icon_${s}x${s}@2x.png >/dev/null || true
done
iconutil -c icns icon.iconset -o "$APP/Contents/Resources/SAMScheduler.icns"
cat > "$APP/Contents/Info.plist" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.samandsain.samscheduler</string>
<key>CFBundleName</key><string>SAM Scheduler</string>
<key>CFBundleDisplayName</key><string>SAM Scheduler</string>
<key>CFBundleExecutable</key><string>SAM Scheduler</string>
<key>CFBundleIconFile</key><string>SAMScheduler</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VER</string>
<key>CFBundleVersion</key><string>$VER</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSHumanReadableCopyright</key><string>Sam&amp;Sain Software, GPL-3.0</string>
</dict></plist>
PL
codesign --force --deep -s - "$APP"
codesign --verify --deep "$APP"
mkdir dmg; cp -R "$APP" dmg/; ln -s /Applications dmg/Applications
hdiutil create -volname "SAM Scheduler $VER" -srcfolder dmg -ov -format UDZO "SAM-Scheduler-$VER-macos-arm64.dmg" >/dev/null
shasum -a 256 SAM-Scheduler-$VER-macos-arm64.dmg
