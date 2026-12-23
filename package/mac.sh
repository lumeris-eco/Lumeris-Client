#!/bin/sh
# Makes "Lumeris Client.dmg" for Apple and Intel processors in the folder given, or in target/package.
set -e
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
out=${1:-$target/package}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0
for arch in aarch64 x86_64; do
    cargo build --release --locked -p eco-client --target $arch-apple-darwin
done

disk="$out/disk"
app="$disk/Lumeris Client.app"
rm -rf "$disk"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$out/icon.iconset"
lipo -create -output "$app/Contents/MacOS/eco-client" \
    "$target/aarch64-apple-darwin/release/eco-client" "$target/x86_64-apple-darwin/release/eco-client"
for size in 16 32 128 256; do
    sips -z $size $size package/icon.png --out "$out/icon.iconset/icon_${size}x$size.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double package/icon.png --out "$out/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$out/icon.iconset" -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Lumeris Client</string>
<key>CFBundleIdentifier</key><string>io.github.lumeris-eco.client</string>
<key>CFBundleExecutable</key><string>eco-client</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.role-playing-games</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
# Without an account at Apple: the system still asks once whether to open it.
codesign --force --sign - "$app"
# How Finder shows the disk: the place of the program and the picture behind it. Finder made this file for a disk of
# this name, so a new name or picture needs a new one.
mkdir "$disk/.background"
cp package/background.tiff "$disk/.background/"
cp package/window.finder "$disk/.DS_Store"
rm -f "$out/Lumeris-Client-mac.dmg"
hdiutil create -quiet -volname "Install Lumeris Client" -srcfolder "$disk" -fs HFS+ -format UDZO "$out/Lumeris-Client-mac.dmg"
echo "$out/Lumeris-Client-mac.dmg"
