#!/bin/sh
# Builds the release binary and wraps it as dist/CedarHub.app (macOS). Writes only inside the
# repository. Usage: scripts/make-app.sh
set -eu
cd "$(dirname "$0")/.."

cargo build --release

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
build=$(git rev-list --count HEAD 2>/dev/null || echo 1)
app=dist/CedarHub.app

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/cedarhub "$app/Contents/MacOS/CedarHub"
cp assets/icon/CedarHub.icns "$app/Contents/Resources/CedarHub.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>CedarHub</string>
    <key>CFBundleDisplayName</key><string>CedarHub</string>
    <key>CFBundleIdentifier</key><string>app.cedarhub</string>
    <key>CFBundleExecutable</key><string>CedarHub</string>
    <key>CFBundleIconFile</key><string>CedarHub</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$build</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
# An ad-hoc signature: enough for this Mac to run the bundle. It is not a Developer ID, so the
# app is for the machine that built it.
codesign --force --sign - "$app" >/dev/null 2>&1 || echo "note: codesign failed; the app still runs on this Mac" >&2

echo "$app ($("$app/Contents/MacOS/CedarHub" --version))"
