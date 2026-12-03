#!/usr/bin/env bash
# 准备 iOS 探针工程：编 transcribe.cpp 的 iOS xcframework、编 spext-core 探针（Rust + UniFFI），
# 把模型和几段 ASCEND 音频放进 App 资源，生成 Xcode 工程。全部放在 $SPEXT_EVAL_HOME/ios-probe。
#
# 先跑：bash eval/setup.sh（克隆 transcribe.cpp、建 venv），并装好 rustup、xcodegen：
#   rustup target add aarch64-apple-ios aarch64-apple-ios-sim ; brew install xcodegen
#
# 环境变量：
#   PROBE_MODELS   要打进 App 的模型（默认 "sensevoice-small qwen3-asr-0.6b"）
#   PROBE_CLIPS    打进 App 的 ASCEND 条数（默认 10，另加一段 30 秒的长音频）
#   PROBE_KV_PATCH 1（默认）= 编译前打上 Qwen3-ASR 的 KV 预分配补丁（patches/），编完还原源码
#   IOS_ARM_ARCH   真机切片的 GGML_CPU_ARM_ARCH，比如 armv8.2-a+dotprod+fp16；空 = 上游默认（不开 dotprod）
#   PROBE_BUNDLE_ID / PROBE_TEAM  真机签名用的 Bundle ID 前缀和开发者 Team ID
set -euo pipefail

HOME_DIR="${SPEXT_EVAL_HOME:-$HOME/.cache/spext-eval}"
SRC="$(cd "$(dirname "$0")" && pwd)"
EVAL="$(cd "$SRC/.." && pwd)"
WORK="$HOME_DIR/ios-probe"
PY="$HOME_DIR/venv/bin/python"
TC="$HOME_DIR/transcribe.cpp"
mkdir -p "$WORK/Probe" "$WORK/core-gen"

[ -d "$TC" ] || { echo "先跑 bash eval/setup.sh"; exit 1; }
command -v xcodegen >/dev/null || { echo "需要 xcodegen：brew install xcodegen"; exit 1; }
command -v cargo >/dev/null || { echo "需要 Rust：https://rustup.rs ，再 rustup target add aarch64-apple-ios aarch64-apple-ios-sim"; exit 1; }

# 1. transcribe.cpp 的 iOS xcframework（真机 arm64 + 模拟器）
cd "$TC"
if [ "${PROBE_KV_PATCH:-1}" = 1 ]; then git apply "$SRC/patches/qwen3-asr-kv-prealloc.patch"; fi
script="$TC/scripts/ci/build_xcframework_probe.sh"
# 只给真机切片加 GGML_CPU_ARM_ARCH（模拟器切片里有 x86_64，不能加 ARM 的 -march）
perl -pe 's#^    local extra=\(\)$#    local extra=()\n    [[ "\$tag" == ios-device && -n "\${IOS_ARM_ARCH:-}" ]] && extra+=(-DGGML_CPU_ARM_ARCH="\$IOS_ARM_ARCH")#' \
  scripts/ci/build_xcframework.sh > "$script"
grep -q IOS_ARM_ARCH "$script" || { echo "上游构建脚本变了，IOS_ARM_ARCH 没注入"; exit 1; }
TRANSCRIBE_XCFRAMEWORK_SLICES="ios-device ios-sim" bash "$script" > "$WORK/xcframework.log" 2>&1 \
  || { git checkout -- src; rm -f "$script"; echo "xcframework 编译失败，见 $WORK/xcframework.log"; exit 1; }
git checkout -- src; rm -f "$script"
grep -E 'HAVE_(DOTPROD|MATMUL_INT8)' "$WORK/xcframework.log" | sort | uniq -c

# 2. spext-core 探针：静态库（两个 iOS 目标）+ 本机动态库（只用来生成 Swift 绑定）
export CARGO_TARGET_DIR="$WORK/core-target"
export IPHONEOS_DEPLOYMENT_TARGET=17.0  # 和工程的最低版本一致，否则内置 SQLite 的目标文件按 SDK 版本编
cd "$SRC/core"
cargo build -q --release --lib --target aarch64-apple-ios-sim
cargo build -q --release --lib --target aarch64-apple-ios
cargo build -q --release --lib
cargo run -q --release --bin uniffi-bindgen -- generate --library "$CARGO_TARGET_DIR/release/libspext_core_probe.dylib" \
  --language swift --out-dir "$WORK/core-gen"
mv -f "$WORK/core-gen/spext_core_probeFFI.modulemap" "$WORK/core-gen/module.modulemap"
# 只链 .a：同一目录下有 .dylib 时 -l 会优先链到动态库
rm -f "$CARGO_TARGET_DIR"/aarch64-apple-ios*/release/*.dylib

# 3. 模型和音频（打进 App 包，键盘从宿主 App 包里读）
cd "$EVAL/.."
MODELS="${PROBE_MODELS:-sensevoice-small qwen3-asr-0.6b}"
$PY eval/fetch_models.py $MODELS
for key in $MODELS; do
  f=$($PY -I -c "import json,sys; print(next(m['file'] for m in json.load(open('eval/models.json'))['models'] if m['key']==sys.argv[1]))" "$key")
  ln -f "$HOME_DIR/models/$f" "$WORK/Probe/$f"
done
[ -f "$HOME_DIR/data/ascend/manifest.jsonl" ] || $PY eval/fetch_ascend.py -n 200
$PY -I - "$HOME_DIR/data/ascend/manifest.jsonl" "$WORK/Probe" "${PROBE_CLIPS:-10}" <<'PYEOF'
import json, sys, shutil, numpy as np, soundfile as sf
man, out, n = sys.argv[1], sys.argv[2], int(sys.argv[3])
rows = [json.loads(l) for l in open(man)]
for r in rows[:n]:
    shutil.copy(r["wav"], f"{out}/{r['id']}.wav")
a = np.concatenate([sf.read(r["wav"], dtype="int16")[0] for r in rows[:40]])
sf.write(f"{out}/zz_long30.wav", a[:16000 * 30], 16000, subtype="PCM_16")
PYEOF

# 4. Xcode 工程
sed -e "s#@EVAL_HOME@#$HOME_DIR#g" -e "s#@SRC@#$SRC#g" \
    -e "s#@BUNDLE_ID@#${PROBE_BUNDLE_ID:-ai.spext.probe}#" -e "s#@TEAM@#${PROBE_TEAM:-}#" \
    "$SRC/project.yml.in" > "$WORK/project.yml"
cd "$WORK" && xcodegen generate --quiet
echo "工程：$WORK/SpextProbe.xcodeproj（模拟器跑法见 eval/ios-probe/run_sim.sh，真机见 README）"
