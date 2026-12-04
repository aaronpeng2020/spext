#!/bin/bash
# Builds SPEXTTests and runs it in a simulator with `simctl spawn … xctest`: the bundle is
# hostless, so no app launches and no debugger attaches (xcodebuild test waits forever for
# one where macOS developer mode is off). Usage: tools/run-unit-tests.sh <simulator UDID>
set -euo pipefail
cd "$(dirname "$0")/.."
UDID=${1:?simulator UDID}
DERIVED=${DERIVED_DATA:-build/DerivedData}
command -v xcodegen >/dev/null && xcodegen generate --quiet
xcodebuild -project SPEXT.xcodeproj -scheme SPEXT -destination "id=$UDID" \
  -derivedDataPath "$DERIVED" build-for-testing -quiet
XCTEST="$(xcode-select -p)/Platforms/iPhoneSimulator.platform/Developer/Library/Xcode/Agents/xctest"
xcrun simctl spawn "$UDID" "$XCTEST" "$PWD/$DERIVED/Build/Products/Debug-iphonesimulator/SPEXTTests.xctest"
