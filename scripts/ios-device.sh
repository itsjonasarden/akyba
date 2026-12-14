#!/bin/sh
# Builds Akyba for iPhone and installs it on the phone plugged into this Mac, signed with a free
# Apple ID's personal team: that team can't sign push notifications, so this build leaves them out
# (everything else works), and iOS stops opening it after 7 days, when it's run again. Sign in
# to Xcode with the Apple ID first (Settings → Accounts). Usage:
#   sh scripts/ios-device.sh TEAM_ID
set -eu

team=${1:?"usage: sh scripts/ios-device.sh TEAM_ID (Xcode → Settings → Accounts → your team)"}
root=$(cd "$(dirname "$0")/.." && pwd)
build="$root/ios/build/device"
mkdir -p "$build"
# Tailscale, built into the app (once; scripts/tailscalekit.sh --again rebuilds it).
sh "$root/scripts/tailscalekit.sh"

device=$(xcrun devicectl list devices 2>/dev/null | awk '/available \(paired\)|connected/ {print $3; exit}')
[ -n "$device" ] || { echo "no iPhone plugged in and paired" >&2; exit 1; }
# xcodebuild knows the phone by its hardware id, which a personal team registers on first build.
xcrun devicectl device info details --device "$device" --json-output "$build/device.json" >/dev/null
udid=$(sed -n 's/.*"udid" *: *"\([^"]*\)".*/\1/p' "$build/device.json" | head -1)

# A free personal team can't sign push notifications, so for one the project is generated without
# them (in place: its entitlements paths are relative to it); a paid team keeps them. The usual
# project is generated again after.
if [ "${AKYBA_FREE_TEAM:-}" = 1 ]; then
  sed -e '/aps-environment:/d' "$root/ios/project.yml" > "$root/ios/project.device.yml"
else
  cp "$root/ios/project.yml" "$root/ios/project.device.yml"
fi
trap 'rm -f "$root/ios/project.device.yml"; (cd "$root/ios" && xcodegen -q)' EXIT
(cd "$root/ios" && xcodegen -q --spec project.device.yml)

xcodebuild -project "$root/ios/Akyba.xcodeproj" -scheme Akyba -configuration Release \
  -destination "id=$udid" -derivedDataPath "$build/derived" \
  -allowProvisioningDeviceRegistration \
  -clonedSourcePackagesDirPath "$root/ios/build/packages" \
  -allowProvisioningUpdates -skipPackagePluginValidation -skipMacroValidation DEVELOPMENT_TEAM="$team" CODE_SIGN_STYLE=Automatic \
  -quiet clean build

app="$build/derived/Build/Products/Release-iphoneos/Akyba.app"
xcrun devicectl device install app --device "$device" "$app"
echo "Installed. On the phone, trust the developer once: Settings → General → VPN & Device Management."
