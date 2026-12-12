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

# The project without push, for a personal team.
sed -e '/aps-environment:/d' "$root/ios/project.yml" > "$root/ios/project.device.yml"
trap 'rm -f "$root/ios/project.device.yml"' EXIT
(cd "$root/ios" && xcodegen -q --spec project.device.yml --project "$build")

device=$(xcrun devicectl list devices 2>/dev/null | awk '/available \(paired\)/ {print $3; exit}')
[ -n "$device" ] || { echo "no iPhone plugged in and paired" >&2; exit 1; }

xcodebuild -project "$build/Akyba.xcodeproj" -scheme Akyba -configuration Debug \
  -destination "generic/platform=iOS" -derivedDataPath "$build/derived" \
  -clonedSourcePackagesDirPath "$root/ios/build/packages" \
  -allowProvisioningUpdates DEVELOPMENT_TEAM="$team" CODE_SIGN_STYLE=Automatic \
  -quiet build

app="$build/derived/Build/Products/Debug-iphoneos/Akyba.app"
xcrun devicectl device install app --device "$device" "$app"
echo "Installed. On the phone, trust the developer once: Settings → General → VPN & Device Management."
