#!/bin/sh
# Builds akyba-sim, Akyba's hands on an iOS simulator (crates/akyba/helpers/akyba-sim.m), for both
# kinds of Mac at once, to the path given. It links only system frameworks: Xcode's simulator
# frameworks are loaded when it runs, so a Mac without Xcode still builds it.
set -eu
out=$1
source=$(dirname "$0")/../crates/akyba/helpers/akyba-sim.m
mkdir -p "$(dirname "$out")"
xcrun clang -fobjc-arc -O2 -Wall -Werror -arch arm64 -arch x86_64 -mmacosx-version-min=12.0 \
  -framework Foundation -framework AppKit -framework CoreGraphics "$source" -o "$out"
