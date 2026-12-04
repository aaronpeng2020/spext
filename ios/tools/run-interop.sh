#!/bin/bash
# Sync interop between the iPhone app's own code (in a simulator) and a "desktop device"
# (crates/spext-ffi/tests/ios_desktop.rs: the desktop's tables, lexicon store and mode
# settings), through the reference server on 127.0.0.1 (a random port, stopped by its pid at
# the end). Usage: tools/run-interop.sh <simulator UDID>   (after run-unit-tests.sh built the
# test bundle, or set BUILD=1 to build it here)
set -euo pipefail
cd "$(dirname "$0")/.."
UDID=${1:?simulator UDID}
ROOT=$(cd .. && pwd)
DERIVED=${DERIVED_DATA:-build/DerivedData}
# bash 3.2 (macOS) exits on `source` of a missing file even with `|| true`.
if [ -f "$HOME/.cargo/env" ]; then source "$HOME/.cargo/env"; fi

if [ "${BUILD:-0}" = 1 ]; then
  command -v xcodegen >/dev/null && xcodegen generate --quiet
  xcodebuild -project SPEXT.xcodeproj -scheme SPEXT -destination "id=$UDID" -derivedDataPath "$DERIVED" build-for-testing -quiet
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/spext-interop.XXXXXX")
SERVER_PID=
cleanup() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
    if kill -0 "$SERVER_PID" 2>/dev/null; then echo "server $SERVER_PID still running" >&2; fi
  fi
  [ "${KEEP:-0}" = 1 ] || rm -rf "$WORK"
}
trap cleanup EXIT
cargo build --quiet --locked --bin spext-sync-server --manifest-path "$ROOT/server/Cargo.toml" --target-dir "$ROOT/server/target"
"$ROOT/server/target/debug/spext-sync-server" --listen 127.0.0.1:0 --db "$WORK/server.db" > "$WORK/server.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 100); do
  URL=$(grep -o 'http://127.0.0.1:[0-9]*' "$WORK/server.log" | head -1 || true)
  [ -n "$URL" ] && break
  sleep 0.1
done
[ -n "${URL:-}" ] || { echo "server didn't start"; cat "$WORK/server.log"; exit 1; }
echo "reference server $URL (pid $SERVER_PID), work $WORK"

desktop() {
  SPEXT_INTEROP_PHASE=$1 SPEXT_INTEROP_DIR="$WORK" SPEXT_INTEROP_URL="$URL" \
    cargo test --quiet --manifest-path "$ROOT/crates/spext-ffi/Cargo.toml" --test ios_desktop -- --nocapture 2>&1 | grep -E "desktop-|panicked|assert|test result"
}
XCTEST="$(xcode-select -p)/Platforms/iPhoneSimulator.platform/Developer/Library/Xcode/Agents/xctest"
iphone() {
  local log="$WORK/ios-$1.log"
  SIMCTL_CHILD_SPEXT_INTEROP_PHASE=$1 SIMCTL_CHILD_SPEXT_INTEROP_DIR="$WORK" \
    xcrun simctl spawn "$UDID" "$XCTEST" -XCTest SPEXTTests.InteropTests \
    "$PWD/$DERIVED/Build/Products/Debug-iphonesimulator/SPEXTTests.xctest" > "$log" 2>&1 || true
  grep -E "error:|Executed [0-9]+ tests?" "$log" | tail -8 || true
  if ! grep -q "with 0 failures" "$log" || grep -q "skipped" "$log"; then return 1; fi
}

desktop desktop-setup
iphone ios-join
desktop desktop-verify
iphone ios-final
desktop desktop-final

# The Sync page's actions (start, cancel, join without uploading, revoke, key recovery, Lost
# device, stop) against the same server.
log="$WORK/ios-service.log"
SIMCTL_CHILD_SPEXT_SYNC_TEST_SERVER="$URL" xcrun simctl spawn "$UDID" "$XCTEST" -XCTest SPEXTTests.SyncServiceTests \
  "$PWD/$DERIVED/Build/Products/Debug-iphonesimulator/SPEXTTests.xctest" > "$log" 2>&1 || true
grep -E "error:|Executed [0-9]+ tests?" "$log" | tail -4 || true
if ! grep -q "with 0 failures" "$log" || grep -q "skipped" "$log"; then
  grep -E "error:" "$log" >&2
  exit 1
fi
echo "interop: all phases passed"
