#!/bin/sh
# Builds libtailscale (Tailscale's library for embedding a node in an app, BSD-3) for Akyba: a static
# library per Mac architecture in target/libtailscale/<arch>/, which crates/akyba-tailscale links
# when built with its "embedded" feature. Needs Go (brew install go). Usage:
#   sh scripts/libtailscale.sh            # both architectures
#   sh scripts/libtailscale.sh arm64      # one
set -eu

# The version Akyba is built and tested with; changed on purpose, like the Rust dependencies.
COMMIT=6e39932dde8ba75d13a79281cb0792d78e74e79f
MACOS_MIN=13.0

root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/target/libtailscale/src"
archs=${1:-"arm64 x86_64"}

if [ ! -d "$src/.git" ]; then
  git clone --quiet https://github.com/tailscale/libtailscale.git "$src"
fi
git -C "$src" fetch --quiet origin "$COMMIT" 2>/dev/null || true
git -C "$src" checkout --quiet "$COMMIT"

# What Akyba adds to it (no logs sent to Tailscale, none on the error output), for these builds alone:
# the checkout is the iPhone app's too. ts_omit_logtail leaves out the part that keeps and sends them.
trap 'rm -f "$src/akyba.go"' EXIT
cp "$root/scripts/libtailscale/akyba.go" "$src/akyba.go"

for arch in $archs; do
  case "$arch" in
    arm64) goarch=arm64 ;;
    x86_64) goarch=amd64 ;;
    *) echo "unknown architecture $arch" >&2; exit 1 ;;
  esac
  out="$root/target/libtailscale/$arch"
  mkdir -p "$out"
  (
    cd "$src"
    GOOS=darwin GOARCH=$goarch CGO_ENABLED=1 MACOSX_DEPLOYMENT_TARGET=$MACOS_MIN \
      CGO_CFLAGS="-arch $arch -mmacos-version-min=$MACOS_MIN" CGO_LDFLAGS="-arch $arch -mmacos-version-min=$MACOS_MIN" \
      go build -tags ts_omit_logtail -buildmode=c-archive -trimpath -ldflags="-s -w" -o "$out/libtailscale.a"
  )
  echo "libtailscale for $arch: $out/libtailscale.a"
done
