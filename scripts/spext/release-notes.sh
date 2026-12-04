#!/usr/bin/env bash
# 生成发布说明草稿（markdown，输出到标准输出）。发布流水线最后一步用，本地也能跑：
#
#   scripts/spext/release-notes.sh <版本> <放安装包的目录>
#
# 内容：CHANGELOG.md 里这一版的段落、下载列表（文件名、大小、SHA-256）、签名状态，
# 没签名的平台附上安装时会遇到什么、怎么过。目录里文件名带 `_unsigned` 的就是没签名的。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
version=${1:?用法：$0 <版本> <目录>}
dir=${2:?用法：$0 <版本> <目录>}

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
size() { du -h "$1" | cut -f1 | tr -d ' '; }

prerelease=""
[[ $version == *-* ]] && prerelease=1

echo "# SPEXT $version"
echo
if [[ -n $prerelease ]]; then
  echo "> 这是测试版。日常使用前请先看 [已知问题和各平台状态](https://github.com/aaronpeng2020/spext#各平台状态)。"
  echo
fi

# CHANGELOG.md 里 `## [版本]` 到下一个 `## ` 之间
notes=$(awk -v v="$version" '
  $0 ~ "^## \\[" v "\\]" { on = 1; next }
  on && /^## / { exit }
  on { print }
' "$ROOT/CHANGELOG.md" |
  # 发布说明不在仓库里渲染，CHANGELOG 的相对链接（docs/...、README.md）换成 GitHub 上的绝对地址
  sed -E 's#\]\((docs/|[A-Z_]+\.md)#](https://github.com/aaronpeng2020/spext/blob/main/\1#g')
if [[ -n ${notes//[[:space:]]/} ]]; then
  echo "$notes"
else
  echo "（CHANGELOG.md 里还没有 $version 这一版的说明）"
fi
echo

echo "## 下载"
echo
echo "| 文件 | 平台 | 大小 | 签名 | SHA-256 |"
echo "|------|------|------|------|---------|"
mac_unsigned="" win_unsigned=""
shopt -s nullglob
for f in "$dir"/*.dmg "$dir"/*.exe "$dir"/*.app.tar.gz; do
  name=$(basename "$f")
  case $name in
    *macos-arm64*) platform="macOS（Apple 芯片）" ;;
    *macos-x64*) platform="macOS（Intel，实验）" ;;
    *windows-x64*) platform="Windows x64" ;;
    *) platform="" ;;
  esac
  if [[ $name == *_unsigned* ]]; then
    signed="**未签名**"
    [[ $name == *macos* ]] && mac_unsigned=1
    [[ $name == *windows* ]] && win_unsigned=1
  else
    signed="已签名"
  fi
  [[ $name == *.app.tar.gz ]] && platform="$platform 自动更新包"
  echo "| \`$name\` | $platform | $(size "$f") | $signed | \`$(sha256 "$f")\` |"
done
echo
echo "校验：下载 \`SHA256SUMS.txt\`，macOS 上 \`shasum -a 256 -c SHA256SUMS.txt\`，Windows 上 \`Get-FileHash <文件> -Algorithm SHA256\`。"
echo

if [[ -n $mac_unsigned ]]; then
  cat <<'EOF'
### macOS：未签名版本怎么打开

这个安装包没有经过 Apple 的 Developer ID 签名和公证，第一次打开时 macOS 会提示「无法验证开发者」或「Apple 无法检查其是否包含恶意软件」。

1. 把 SPEXT 拖进「应用程序」，双击打开一次，看到提示后点「完成」（不要点「移到废纸篓」）。
2. 打开「系统设置 → 隐私与安全性」，往下找到「已阻止打开 SPEXT」，点「仍要打开」，输入密码。
3. 之后就能正常打开。也可以在终端里执行 `xattr -dr com.apple.quarantine /Applications/SPEXT.app`。

未签名的版本每次更新后，系统可能要你重新授权麦克风、辅助功能，钥匙串里的 API Key 和同步密钥也可能要再允许一次访问（见 [常见问题](https://github.com/aaronpeng2020/spext/blob/main/docs/user-guide.md#6-常见问题)）。

EOF
fi
if [[ -n $win_unsigned ]]; then
  cat <<'EOF'
### Windows：未签名版本怎么安装

这个安装包没有代码签名，运行时 Windows SmartScreen 会提示「Windows 已保护你的电脑」。点「更多信息」→「仍要运行」即可。部分杀毒软件可能会拦截未签名的程序，请以 SHA-256 校验文件确认下载完整。

EOF
fi

cat <<'EOF'
## 文档

- [使用说明](https://github.com/aaronpeng2020/spext/blob/main/docs/user-guide.md)
- [隐私说明](https://github.com/aaronpeng2020/spext/blob/main/docs/privacy.md)
- [第三方许可证](https://github.com/aaronpeng2020/spext/blob/main/THIRD_PARTY_NOTICES.md)

SPEXT 的桌面端基于 [Handy](https://github.com/cjpais/Handy)（MIT），不是 Handy 的官方版本。
EOF
