#!/usr/bin/env bash
# 在模拟器里跑 ios/SpextCore 的 Swift 测试（SpextCoreTests；有 CTranscribe.xcframework 时 SpextASRTests 也在包里，
# 没有模型时它的识别测试自己跳过）。
#   - 先跑 build-core.sh（只编模拟器切片，除非已经有 xcframework 且 SPEXT_SKIP_BUILD=1）；
#   - 起一个参考同步服务端（server/，只听 127.0.0.1 随机端口），把地址传进模拟器，跑完按进程号关掉；
#   - 用一个名字带 SPEXT 的模拟器（没有就建，跑完关掉；SPEXT_SIM_DELETE=1 时删掉）。不碰别的模拟器。
#
# 用法：bash ios/scripts/test-core.sh [测试包[:类[/方法]] ...]
#   比如 SpextCoreTests、SpextCoreTests:SyncTests、SpextASRTests:SpextASRUnitTests；不写就跑全部
#   SPEXT_* 环境变量会传进模拟器（比如识别测试的 SPEXT_ASR_MODELS、SPEXT_ASR_MANIFEST）
# 环境变量：
#   SPEXT_SIM_NAME      模拟器名字（默认 SPEXT-Core）
#   SPEXT_SIM_DEVICE    新建时用的机型（默认 iPhone 17 Pro，没有就用第一个 iPhone）
#   SPEXT_SIM_DELETE=1  跑完删掉模拟器
#   SPEXT_SKIP_BUILD=1  不重新编 Rust
#   SPEXT_IOS_CACHE     DerivedData 放哪（默认 ~/.cache/spext-ios）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PKG="$ROOT/ios/SpextCore"
CACHE="${SPEXT_IOS_CACHE:-$HOME/.cache/spext-ios}"
DERIVED="$CACHE/DerivedData-core"
SIM_NAME="${SPEXT_SIM_NAME:-SPEXT-Core}"
case "$SIM_NAME" in *SPEXT*) ;; *) echo "模拟器名字要带 SPEXT" >&2; exit 1 ;; esac

if [ "${SPEXT_SKIP_BUILD:-0}" != 1 ] || [ ! -d "$PKG/Frameworks/SpextCoreFFI.xcframework" ]; then
    SPEXT_CORE_SLICES="${SPEXT_CORE_SLICES:-ios-sim}" bash "$ROOT/ios/scripts/build-core.sh"
fi

# ---- 模拟器 ----
udid=$(xcrun simctl list devices -j | python3 -c '
import json, sys
name = sys.argv[1]
for rt, devs in json.load(sys.stdin)["devices"].items():
    for d in devs:
        if d["name"] == name and d.get("isAvailable", True) and "iOS" in rt:
            print(d["udid"]); raise SystemExit
' "$SIM_NAME")
if [ -z "$udid" ]; then
    runtime=$(xcrun simctl list runtimes -j | python3 -c '
import json, sys
rts = [r for r in json.load(sys.stdin)["runtimes"] if r["platform"] == "iOS" and r["isAvailable"]]
print(rts[-1]["identifier"] if rts else "")')
    [ -n "$runtime" ] || { echo "没有可用的 iOS 模拟器运行时（xcodebuild -downloadPlatform iOS）" >&2; exit 1; }
    want="${SPEXT_SIM_DEVICE:-iPhone 17 Pro}"
    dtype=$(xcrun simctl list devicetypes -j | python3 -c '
import json, sys
want = sys.argv[1]
types = [t for t in json.load(sys.stdin)["devicetypes"] if t["name"].startswith("iPhone")]
pick = [t for t in types if t["name"] == want] or types
print(pick[0]["identifier"])' "$want")
    udid=$(xcrun simctl create "$SIM_NAME" "$dtype" "$runtime")
    echo "建了模拟器 $SIM_NAME ($udid)" >&2
fi

# ---- 参考服务端 ----
server_bin="${SPEXT_SYNC_SERVER_BIN:-}"
if [ -z "$server_bin" ]; then
    cargo build --quiet --locked --release --manifest-path "$ROOT/server/Cargo.toml" --bin spext-sync-server
    server_bin="$ROOT/server/target/release/spext-sync-server"
fi
tmp="$(mktemp -d)"
server_pid=""
cleanup() {
    local rc=$?
    if [ -n "$server_pid" ]; then
        kill "$server_pid" 2>/dev/null || true
        wait "$server_pid" 2>/dev/null || true
    fi
    xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true
    if [ "${SPEXT_SIM_DELETE:-0}" = 1 ]; then
        xcrun simctl delete "$udid" >/dev/null 2>&1 || true
    fi
    rm -rf "$tmp"
    exit "$rc"
}
trap cleanup EXIT
"$server_bin" --listen 127.0.0.1:0 --db "$tmp/server.db" > "$tmp/server.out" 2>"$tmp/server.err" &
server_pid=$!
url=""
for _ in $(seq 1 100); do
    url=$(sed -n 's#.*listening on \(http://127\.0\.0\.1:[0-9]*\).*#\1#p' "$tmp/server.out" | head -1)
    [ -n "$url" ] && break
    kill -0 "$server_pid" 2>/dev/null || { cat "$tmp/server.err" >&2; exit 1; }
    sleep 0.1
done
[ -n "$url" ] || { echo "服务端没起来" >&2; exit 1; }
echo "同步服务端：${url}（pid ${server_pid}）" >&2

# ---- 测试 ----
# 不用 `xcodebuild test`：在没开开发者模式（DevToolsSecurity）的机器上，xcodebuild 起的 xctest 带着
# wait_for_debugger 停住（状态 Ts）、永远不往下跑（docs/m6.md「实现时的调整」）。改成先 build-for-testing，
# 再用 simctl spawn 直接跑模拟器里的 xctest 代理；CI 和本机走同一条路。
xcrun simctl boot "$udid" >/dev/null 2>&1 || true
xcrun simctl bootstatus "$udid" -b >/dev/null
cd "$PKG"
xcodebuild build-for-testing \
    -scheme SpextCore-Package \
    -destination "platform=iOS Simulator,id=$udid" \
    -derivedDataPath "$DERIVED" \
    -skipPackagePluginValidation > "$tmp/build.log" 2>&1 || {
    grep -E "error:" "$tmp/build.log" | head -20 >&2
    tail -20 "$tmp/build.log" >&2
    exit 1
}
P="$DERIVED/Build/Products/Debug-iphonesimulator"
agent="$(xcrun --sdk iphonesimulator --show-sdk-platform-path)/Developer/Library/Xcode/Agents/xctest"

# 要跑的：参数是「测试包」或「测试包:类[/方法]」，默认是编出来的全部测试包
targets=("$@")
if [ ${#targets[@]} = 0 ]; then
    # 内存测试单独一个进程先跑：词典是进程级的，别的测试载过以后就量不到增量了
    [ -d "$P/SpextCoreTests.xctest" ] && targets+=("SpextCoreTests:MemoryTests")
    for b in "$P"/*.xctest; do targets+=("$(basename "$b" .xctest)"); done
fi

# 把 SPEXT_* 环境变量传进模拟器里的进程（simctl 只传 SIMCTL_CHILD_ 开头的）
env_args=(SIMCTL_CHILD_DYLD_FRAMEWORK_PATH="$P:$P/PackageFrameworks" SIMCTL_CHILD_SPEXT_SYNC_TEST_SERVER="$url")
while IFS='=' read -r k v; do
    case "$k" in SPEXT_SYNC_TEST_SERVER) ;; SPEXT_*) env_args+=("SIMCTL_CHILD_$k=$v") ;; esac
done < <(env)

rc=0
for t in "${targets[@]}"; do
    bundle="${t%%:*}"
    filter="All"
    [ "$bundle" != "$t" ] && filter="${t#*:}"
    [ -d "$P/$bundle.xctest" ] || { echo "没有测试包 $bundle" >&2; rc=1; continue; }
    echo "=== $bundle ($filter) ===" >&2
    set +e
    env "${env_args[@]}" xcrun simctl spawn "$udid" "$agent" -XCTest "$filter" "$P/$bundle.xctest" \
        > "$tmp/$bundle.log" 2>&1
    r=$?
    set -e
    grep -E "^Test Case .*(passed|failed|skipped)|error:|SPEXT-[A-Z]+ |^Test Suite 'All tests'|Executed [0-9]+ test" "$tmp/$bundle.log" || true
    if [ "$r" != 0 ] || grep -qE "^Test Case .* failed|with [1-9][0-9]* failures?" "$tmp/$bundle.log"; then
        echo "$bundle 失败（退出码 ${r}），日志末尾：" >&2
        tail -30 "$tmp/$bundle.log" >&2
        rc=1
    fi
done
exit "$rc"
