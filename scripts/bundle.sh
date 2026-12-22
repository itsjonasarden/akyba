#!/bin/sh
# Builds Akyba.app (release build, icon, the Claude plugin inside) and signs it.
# `--install` also puts it in /Applications, replacing an older Akyba.app there.
# `--dmg` builds it twice, for Apple Silicon and for Intel, each in a disk image of its own:
# one app for both would carry both programs, twice the download for everyone.
# `--test` builds "Akyba Test.app" instead, the app to try for a day beside the released one before a
# release: its own identity, name, icon and data (`akyba_core::channel`), and no updates.
# `--from <folder>` builds nothing: it bundles the `akyba` and `akyba-mcp` (and `akyba-sim`, when
# it's there) already built in that folder, on another Mac say, and signs them here.
set -eu
cd "$(dirname "$0")/.."
mode= channel=released from=
while [ $# -gt 0 ]; do
  case $1 in
    --install | --dmg) mode=$1 ;;
    --test) channel=test ;;
    --from)
      from=${2:-}
      if [ ! -x "$from/akyba" ] || [ ! -x "$from/akyba-mcp" ]; then
        echo "--from needs a folder with akyba and akyba-mcp in it, built already." >&2
        exit 2
      fi
      shift
      ;;
    *)
      echo "bundle.sh doesn't know $1" >&2
      exit 2
      ;;
  esac
  shift
done
if [ "$mode" = "--dmg" ] && [ "$channel$from" != released ]; then
  echo "A disk image is only of the released app, built here." >&2
  exit 2
fi
case $channel in
  released) name="Akyba" bundle_id=dev.akyba.workbench icon=Akyba ;;
  test) name="Akyba Test" bundle_id=dev.akyba.workbench.test icon=AkybaTest ;;
esac
# Where cargo puts what it builds.
built=${CARGO_TARGET_DIR:-target}

# A `.noindex` folder, so Spotlight doesn't list the build next to the installed app.
out=target/bundle.noindex
rm -rf target/release/Akyba.app target/release/dmg
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# Who signs: the publisher's "Developer ID Application" certificate when it's in the keychain, so
# the app can be notarised and opens like any other; else the self-signed "Akyba Code Signing"
# (same identity every version, but a downloaded copy is opened once with Open Anyway); else an
# ad-hoc signature, for anyone building it themselves.
developer_id=$(security find-identity -v -p codesigning 2>/dev/null | awk -F'"' '/"Developer ID Application: / { print $2; exit }')
self_signed=$(security find-identity -p codesigning 2>/dev/null | awk '/"Akyba Code Signing"/ { print $2; exit }')
# The notarytool profile holding the Apple ID's app-specific password (`xcrun notarytool
# store-credentials`).
notary_profile=${AKYBA_NOTARY_PROFILE:-akyba-notary}

# Signs `$1` (the app). With a Developer ID, every piece is signed inside out with the hardened
# runtime and a secure timestamp, which notarisation requires; Sparkle's helpers first, as its
# documentation lists them.
sign_app() {
  if [ -n "$developer_id" ]; then
    sign="codesign --force --timestamp --options runtime --sign"
    sparkle_dir="$1/Contents/Frameworks/Sparkle.framework/Versions/B"
    if [ "$channel" = released ]; then
      $sign "$developer_id" "$sparkle_dir/XPCServices/Installer.xpc"
      $sign "$developer_id" --preserve-metadata=entitlements "$sparkle_dir/XPCServices/Downloader.xpc"
      $sign "$developer_id" "$sparkle_dir/Autoupdate"
      $sign "$developer_id" "$sparkle_dir/Updater.app"
      $sign "$developer_id" "$1/Contents/Frameworks/Sparkle.framework"
    fi
    $sign "$developer_id" "$1/Contents/MacOS/akyba-mcp"
    $sign "$developer_id" "$1/Contents/MacOS/akyba-sim"
    $sign "$developer_id" "$1"
    echo "Signed with $developer_id"
  else
    codesign --force --deep --sign "${self_signed:--}" "$1"
    if [ -n "$self_signed" ]; then echo "Signed with Akyba Code Signing ($self_signed)"; fi
  fi
}

# Sends the disk image `$1` to Apple and staples the ticket to it, so it opens without a warning,
# offline too. Only with a Developer ID. With one, a notary profile that can't be read stops the
# build: a locked keychain once let 0.7.1 go out signed but not notarised, with only a warning.
notarise() {
  [ -n "$developer_id" ] || return 0
  if ! xcrun notarytool history --keychain-profile "$notary_profile" >/dev/null 2>&1; then
    echo "Can't read the notary profile \"$notary_profile\" (keychain locked?): $1 would go out un-notarised. Stopped." >&2
    exit 1
  fi
  codesign --force --timestamp --sign "$developer_id" "$1"
  xcrun notarytool submit "$1" --keychain-profile "$notary_profile" --wait
  xcrun stapler staple "$1"
  echo "Notarised $1"
}

# What the released app's Info.plist says of updates, for `$1` (the kind of Mac); nothing for the test
# app, which the released one's feed would turn into that one.
updates() {
  [ "$channel" = released ] || return 0
  cat <<PLIST
  <!-- Updates: the newest GitHub release's feed, signed with the key in the publisher's keychain;
       checked once a day, so an update put off with Remind me later comes back the next day. -->
  <key>SUFeedURL</key><string>https://github.com/itsjonasarden/akyba/releases/latest/download/appcast-$1.xml</string>
  <key>SUPublicEDKey</key><string>L6qK9LpfH0C48mSjQNc4JAnNxO7rokEYbdIR5gemae0=</string>
  <key>SUEnableAutomaticChecks</key><true/>
  <key>SUScheduledCheckInterval</key><integer>86400</integer>
PLIST
}

# The app for one kind of Mac (`apple-silicon` or `intel`) from its program, in `$app`. Each
# kind reads its own update feed, so Sparkle only ever offers it the build made for it.
bundle() {
  kind=$1
  binary=$2
  app=$out/$kind/$name.app
  # A program from before Akyba Test would take itself for the released app, and use its data.
  if [ "$channel" = test ] && ! LC_ALL=C grep -aqF "$bundle_id" "$binary"; then
    echo "$binary doesn't know Akyba Test: build it from a checkout that has it." >&2
    exit 1
  fi
  rm -rf "$app"
  mkdir -p "$out" "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$binary" "$app/Contents/MacOS/akyba"
  # The agents' simulator tools: Akyba's MCP server, built with the app, and its hands on a
  # simulator, built for both kinds of Mac.
  cp "$(dirname "$binary")/akyba-mcp" "$app/Contents/MacOS/akyba-mcp"
  if [ -n "$from" ] && [ -x "$from/akyba-sim" ]; then
    cp "$from/akyba-sim" "$app/Contents/MacOS/akyba-sim"
  else
    sh scripts/akyba-sim.sh "$app/Contents/MacOS/akyba-sim"
  fi
  cp "crates/akyba/assets/app/$icon.icns" "$app/Contents/Resources/$icon.icns"
  if [ "$channel" = released ]; then
    # Sparkle, which Akyba loads at launch to update itself from the GitHub releases.
    sparkle=$(sh scripts/sparkle.sh)
    mkdir -p "$app/Contents/Frameworks"
    cp -R "$sparkle/Sparkle.framework" "$app/Contents/Frameworks/"
  fi
  cp -R plugin "$app/Contents/Resources/plugin"
  # The assistants' sounds, where the app plays them from and its notifications find them by name.
  mkdir -p "$app/Contents/Library/Sounds"
  cp crates/akyba/assets/sounds/*.caf "$app/Contents/Library/Sounds/"

  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleExecutable</key><string>akyba</string>
  <key>CFBundleIconFile</key><string>$icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key><string>$name finds your other Macs, and lets your phone find this one, on the local network.</string>
$(updates "$kind")
</dict>
</plist>
PLIST

  sign_app "$app"
  echo "Built $app ($version, $kind)"
}

# `$app` packed into target/Akyba-<version>-<kind>.dmg, compressed with LZMA (ULMO), which every
# macOS Akyba runs on opens and which packs tighter than the default.
disk_image() {
  kind=$1
  stage=$out/dmg
  rm -rf "$stage"
  mkdir -p "$stage"
  cp -R "$app" "$stage/Akyba.app"
  # How to get past Gatekeeper, only where it's needed: a notarised Akyba opens like any app.
  if [ -z "$developer_id" ]; then cp scripts/how-to-open.txt "$stage/How to open Akyba.txt"; fi
  dmg="target/Akyba-$version-$kind.dmg"
  rm -f "$dmg"
  if command -v uvx >/dev/null 2>&1; then
    # Laid out with a background and Akyba's icon on the disk (scripts/dmg.py).
    uvx --quiet --from dmgbuild==1.6.7 dmgbuild -s scripts/dmg.py -D stage="$stage" "Akyba $version" "$dmg"
  else
    # Without uv, a plain image: the same files, in Finder's default window.
    ln -s /Applications "$stage/Applications"
    hdiutil create -quiet -volname "Akyba $version" -srcfolder "$stage" -format ULMO "$dmg"
  fi
  rm -rf "$stage"
  notarise "$dmg"
  echo "Built $dmg"
}

# Akyba's own Tailscale node, for phones, is built in when libtailscale is there for the
# architecture, or Go is here to build it (scripts/libtailscale.sh). Without it Akyba builds the same,
# and phones reach it only on this Mac.
tailscale() {
  # One built before Akyba's addition to it would still send its log to Tailscale: built again.
  if grep -qs AkybaKeepLogsHere "target/libtailscale/$1/libtailscale.h" || { command -v go >/dev/null 2>&1 && sh scripts/libtailscale.sh "$1" >/dev/null; }; then
    echo "--features tailscale"
  fi
}

if [ "$mode" = "--dmg" ]; then
  for kind in apple-silicon intel; do
    case $kind in apple-silicon) target=aarch64-apple-darwin arch=arm64 ;; intel) target=x86_64-apple-darwin arch=x86_64 ;; esac
    # shellcheck disable=SC2046
    cargo build --release -p akyba --target "$target" $(tailscale "$arch")
    bundle "$kind" "$built/$target/release/akyba"
    disk_image "$kind"
  done
else
  case $(uname -m) in arm64) kind=apple-silicon ;; *) kind=intel ;; esac
  if [ -z "$from" ]; then
    # shellcheck disable=SC2046
    cargo build --release -p akyba $(tailscale "$(uname -m)")
  fi
  bundle "$kind" "${from:-$built/release}/akyba"
fi

if [ "$mode" = "--install" ]; then
  rm -rf "/Applications/$name.app"
  cp -R "$app" "/Applications/$name.app"
  echo "Installed /Applications/$name.app"
fi
