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
    <key>NSMicrophoneUsageDescription</key><string>CedarHub records the synth you plugged in, when you press Record in Music.</string>
</dict>
</plist>
PLIST
# Signed with the identity of scripts/make-signing-identity.sh when this Mac has it: then every
# build is the same application to the Keychain, and its "Always Allow" lasts over updates.
# Otherwise an ad-hoc signature: enough for this Mac to run the bundle, but new with every
# build. Neither is a Developer ID, so the app is for the machine that built it.
identity="CedarHub Local Signing"
signed=""
if security find-identity -p codesigning 2>/dev/null | grep -q "\"$identity\""; then
    if codesign --force --sign "$identity" "$app" >/dev/null 2>&1; then
        signed="signed as $identity"
    else
        echo "note: could not sign as \"$identity\" (codesign was not let at the key?); using an ad-hoc signature" >&2
    fi
fi
if [ -z "$signed" ]; then
    signed="ad-hoc signature"
    codesign --force --sign - "$app" >/dev/null 2>&1 || echo "note: codesign failed; the app still runs on this Mac" >&2
fi

echo "$app ($("$app/Contents/MacOS/CedarHub" --version), $signed)"
