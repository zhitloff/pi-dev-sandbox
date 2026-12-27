#!/bin/sh
# Builds a drag-to-install macOS DMG for pi-dev-sandbox:
#   pi-dev-sandbox.app  +  Applications -> /Applications  with a Finder icon layout.
#
# Usage:
#   scripts/make-dmg.sh            # package the already built target/bundle/pi-dev-sandbox.app
#   scripts/make-dmg.sh --rebuild  # run `rune bundle --format app` first (rebuilds the binary)
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APP="target/bundle/pi-dev-sandbox.app"

if [ "${1:-}" = "--rebuild" ] || [ ! -d "$APP" ]; then
    rune bundle --format app
fi

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' \
    "$APP/Contents/Info.plist" 2>/dev/null || echo 0.1.0)"
DMG_OUT="dist/pi-dev-sandbox-${VERSION}-macos-aarch64.dmg"
VOLNAME="pi-dev-sandbox ${VERSION}"

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/pi-dev-sandbox-dmg-stage.XXXXXX")"
RW="$(mktemp -u "${TMPDIR:-/tmp}/pi-dev-sandbox-rw.XXXXXX").dmg"
MOUNT_DIR=""
cleanup() {
    if [ -n "$MOUNT_DIR" ] && [ -d "$MOUNT_DIR" ]; then
        hdiutil detach "$MOUNT_DIR" -force -quiet 2>/dev/null || true
    fi
    rm -rf "$STAGE" "$RW"
}
trap cleanup EXIT

cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"

hdiutil create -quiet -volname "$VOLNAME" -srcfolder "$STAGE" -fs HFS+ -format UDRW -ov "$RW"
MOUNT_DIR="$(hdiutil attach "$RW" -nobrowse -noautoopen | sed -n 's#^.*\(/Volumes/.*\)$#\1#p' | tail -1)"
if [ -z "$MOUNT_DIR" ] || [ ! -d "$MOUNT_DIR" ]; then
    echo "make-dmg: failed to mount writable image" >&2
    exit 1
fi

# Finder knows the volume by the basename of its mount point (macOS appends " 1"
# when another mounted volume already has the same name).
DISK_NAME="$(basename "$MOUNT_DIR")"
# Best effort: if Automation permission is denied, the Applications alias is still in the image.
osascript - "$DISK_NAME" <<'APPLESCRIPT' >/dev/null 2>&1 || true
on run argv
    set diskName to item 1 of argv
    tell application "Finder"
        tell disk diskName
            open
            set current view of container window to icon view
            set toolbar visible of container window to false
            set statusbar visible of container window to false
            set the bounds of container window to {220, 180, 880, 580}
            set viewOptions to the icon view options of container window
            set arrangement of viewOptions to not arranged
            set icon size of viewOptions to 96
            set text size of viewOptions to 13
            set position of item "pi-dev-sandbox.app" of container window to {170, 190}
            set position of item "Applications" of container window to {490, 190}
            close
            open
            update without registering applications
            delay 1
        end tell
    end tell
end run
APPLESCRIPT

sync
hdiutil detach "$MOUNT_DIR" -quiet
MOUNT_DIR=""

mkdir -p "$(dirname "$DMG_OUT")"
hdiutil convert "$RW" -quiet -format UDZO -imagekey zlib-level=9 -o "$DMG_OUT" -ov

# Keep the bundle output in sync with dist/.
cp "$DMG_OUT" "target/bundle/pi-dev-sandbox-macos-aarch64.dmg"

echo "DMG: $DMG_OUT"
shasum -a 256 "$DMG_OUT"
