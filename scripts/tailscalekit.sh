#!/bin/sh
# Builds TailscaleKit (Tailscale's library for embedding a node in an app, BSD-3) for the iPhone
# app: ios/build/TailscaleKit.xcframework, device and simulator. The phone then joins the person's
# tailnet itself, signed in once in the browser, with no Tailscale app to install. Needs Go and
# Xcode; the same libtailscale commit as the Mac (scripts/libtailscale.sh). Usage:
#   sh scripts/tailscalekit.sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/ios/build/TailscaleKit.xcframework"
[ -d "$out" ] && [ "${1:-}" != "--again" ] && exit 0
# The checkout scripts/libtailscale.sh pins, in the shared build folder.
sh "$root/scripts/libtailscale.sh" arm64 >/dev/null
src="$root/target/libtailscale/src"
# Its xcframework step won't write over an earlier one.
rm -rf "$src/swift/build/Build/Products/Release-iphonefat"
(cd "$src/swift" && make ios-fat >/dev/null)
mkdir -p "$root/ios/build"
rm -rf "$out"
cp -R "$src/swift/build/Build/Products/Release-iphonefat/TailscaleKit.xcframework" "$out"
echo "Built $out"
