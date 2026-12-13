#!/bin/sh
# The phone's half of the agents test: runs AkybaUITests' scenarios in the simulator against a
# spike Akyba that's already listening on [::1]:$AKYBA_TEST_PORT, for $AKYBA_TEST_AGENT, and prints
# the AGENTS-TEST lines the runner puts in its table. The app is installed fresh, so it knows only
# that Mac.
#   AKYBA_TEST_PORT=7391 AKYBA_TEST_AGENT=claude sh scripts/ios-agents-test.sh
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
device=${AKYBA_TEST_SIMULATOR:-$(xcrun simctl list devices booted -j | /usr/bin/python3 -c 'import json,sys; d=json.load(sys.stdin)["devices"]; print(next(x["udid"] for r in d.values() for x in r if x["state"]=="Booted"))')}
data=${TMPDIR:-/tmp}/akyba-agents-test-ios
cd "$root/ios"
xcodegen -q
xcrun simctl uninstall "$device" dev.akyba.phone >/dev/null 2>&1 || true
xcodebuild build-for-testing -scheme AkybaUITests -destination "platform=iOS Simulator,id=$device" \
  -derivedDataPath "$data" -skipPackagePluginValidation -skipMacroValidation -quiet
TEST_RUNNER_AKYBA_TEST_PORT="$AKYBA_TEST_PORT" TEST_RUNNER_AKYBA_TEST_AGENT="${AKYBA_TEST_AGENT:-claude}" \
  xcodebuild test-without-building -scheme AkybaUITests -destination "platform=iOS Simulator,id=$device" \
  -derivedDataPath "$data" 2>&1 | grep -E '^AGENTS-TEST ' || true
