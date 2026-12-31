#!/bin/bash
# Makes yub4-tify.app out of one or more builds of the binary, and the zip the updater looks for.
#
#   scripts/package-macos.sh target/release/yub4-tify
#   scripts/package-macos.sh target/{aarch64,x86_64}-apple-darwin/release/yub4-tify
#
# The signature is ad hoc: on another Mac, macOS asks before it opens the app for the first time.
set -euo pipefail
[ $# -gt 0 ] || { echo "usage: $0 <yub4-tify binary>..." >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)
out="$root/dist/macos"
app="$out/yub4-tify.app"
rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

lipo -create "$@" -output "$app/Contents/MacOS/yub4-tify"
chmod 755 "$app/Contents/MacOS/yub4-tify"
archs=$(lipo -archs "$app/Contents/MacOS/yub4-tify")
case "$archs" in *" "*) archs=universal ;; esac

icons=$(mktemp -d)/yub4-tify.iconset
mkdir "$icons"
for size in 16 32 128 256; do
    sips -z $size $size "$root/assets/logo-256.png" --out "$icons/icon_${size}x$size.png" >/dev/null
done
cp "$icons/icon_32x32.png" "$icons/icon_16x16@2x.png"
cp "$icons/icon_256x256.png" "$icons/icon_128x128@2x.png"
iconutil -c icns "$icons" -o "$app/Contents/Resources/yub4-tify.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>yub4-tify</string>
<key>CFBundleIdentifier</key><string>dev.yub4-arema.yub4-tify</string>
<key>CFBundleExecutable</key><string>yub4-tify</string>
<key>CFBundleIconFile</key><string>yub4-tify</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.music</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>yub4-tify looks for Cast, Sonos and DLNA speakers on your network.</string>
<key>NSBonjourServices</key><array><string>_googlecast._tcp</string></array>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"

codesign --force --sign - "$app"
codesign --verify --strict "$app"

zip="$out/yub4-tify-$version-macos-$archs.zip"
ditto -c -k --keepParent "$app" "$zip"
(cd "$out" && shasum -a 256 "$(basename "$zip")" | tee SHA256SUMS.txt)
