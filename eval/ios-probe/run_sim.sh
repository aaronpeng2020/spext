#!/usr/bin/env bash
# 在 iOS 模拟器里跑探针：每个模型把 ASCEND 前 N 条（默认 41，首条当预热不计分）识别一遍，打印 MER、耗时、内存。
# 先跑 setup.sh。模拟器是 Mac 上的进程：速度和内存都不代表 iPhone，只用来确认能编、能跑、结果和 Mac 一致。
set -euo pipefail
HOME_DIR="${SPEXT_EVAL_HOME:-$HOME/.cache/spext-eval}"
SRC="$(cd "$(dirname "$0")" && pwd)"
WORK="$HOME_DIR/ios-probe"
PY="$HOME_DIR/venv/bin/python"
MAN="$HOME_DIR/data/ascend/manifest.jsonl"
N="${N:-41}"
DEVICE="${SIM_DEVICE:-iPhone 17}"

UDID=$(xcrun simctl list devices available -j | "$PY" -I -c "import json,sys; d=json.load(sys.stdin)['devices']; print(next(x['udid'] for v in d.values() for x in v if x['name']==sys.argv[1]))" "$DEVICE")
xcrun simctl boot "$UDID" 2>/dev/null || true
xcodebuild -project "$WORK/SpextProbe.xcodeproj" -scheme ProbeApp -configuration Release \
  -destination "platform=iOS Simulator,id=$UDID" -derivedDataPath "$WORK/build-sim" CODE_SIGNING_ALLOWED=NO build -quiet
xcrun simctl install "$UDID" "$WORK/build-sim/Build/Products/Release-iphonesimulator/ProbeApp.app"
BUNDLE=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$WORK/build-sim/Build/Products/Release-iphonesimulator/ProbeApp.app/Info.plist")

"$PY" -I -c "import json,sys; rows=[json.loads(l) for l in open(sys.argv[1])][:int(sys.argv[2])]; print(''.join(f\"{r['id']}\t{r['wav']}\n\" for r in rows), end='')" "$MAN" "$N" > "$WORK/clips.tsv"
mkdir -p "$WORK/runs"
runs=()
for m in "$WORK"/Probe/*.gguf; do
  name=$(basename "$m" .gguf); lang=zh; ctx=1024
  case "$name" in SenseVoice*) lang=auto; ctx=0 ;; esac
  SIMCTL_CHILD_PROBE_MODEL="$m" SIMCTL_CHILD_PROBE_LIST="$WORK/clips.tsv" SIMCTL_CHILD_PROBE_LANG=$lang \
  SIMCTL_CHILD_PROBE_NCTX=$ctx SIMCTL_CHILD_PROBE_THREADS="${THREADS:-4}" \
    xcrun simctl launch --console-pty "$UDID" "$BUNDLE" 2>&1 | grep '^{' > "$WORK/runs/$name.jsonl"
  runs+=("$WORK/runs/$name.jsonl")
done
SIMCTL_CHILD_PROBE_CORE=1 xcrun simctl launch --console-pty "$UDID" "$BUNDLE" 2>&1 | grep '^{'
"$PY" -I "$SRC/analyze.py" "$MAN" "${runs[@]}"
