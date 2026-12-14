#!/usr/bin/env bash
#
# 构建 arm64 与 Intel(x86_64) 两个架构的 DMG 安装包，供 GitHub Releases 分发。
#
#   ./tools/make-release.sh
#
# 产物：
#   dist/release/Mole-<version>-arm64.dmg
#   dist/release/Mole-<version>-intel.dmg
#
# 前置：
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin
#   cargo build --release --target aarch64-apple-darwin
#   cargo build --release --target x86_64-apple-darwin
#
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"
BUNDLE_ID="dev.mole.rs"
OUT="dist/release"
STAGE="dist/release/.stage"

echo "==> 打包 Mole ${VERSION}（arm64 + Intel）"

rm -rf "$OUT"
mkdir -p "$OUT"

package() {
  local triple="$1"
  local label="$2"
  local bin="target/$triple/release/mole"
  local stage_dir="$STAGE/$label"
  local app="$stage_dir/Mole.app"

  if [ ! -x "$bin" ]; then
    echo "缺少二进制 $bin" >&2
    echo "先执行：cargo build --release --target $triple" >&2
    exit 1
  fi

  rm -rf "$stage_dir"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

  cp "$bin" "$app/Contents/MacOS/mole"
  chmod +x "$app/Contents/MacOS/mole"

  # 规则文件随包：用户可单独替换，不必重装
  cp rules.json "$app/Contents/Resources/rules.json"
  cp assets/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"

  sed -e "s|<string>0\.1\.0</string>|<string>$VERSION</string>|g" \
      -e "s|<string>dev\.mole\.rs</string>|<string>$BUNDLE_ID</string>|g" \
      Info.plist > "$app/Contents/Info.plist"
  printf 'APPL????' > "$app/Contents/PkgInfo"

  # 临时签名：让 TCC（完全磁盘访问、废纸篓）能稳定记住 app 身份
  codesign --force --deep --sign - "$app" 2>/dev/null || \
    echo "    （$label 签名跳过）"

  # DMG 里放一个 Applications 软链，用户拖拽即可安装
  ln -s /Applications "$stage_dir/Applications"

  local dmg="$OUT/Mole-$VERSION-$label.dmg"
  hdiutil create -volname "Mole $label" -srcfolder "$stage_dir" -ov -format UDZO "$dmg" >/dev/null
  printf '  ✓ %-40s %s\n' "$dmg" "$(du -h "$dmg" | cut -f1)"
}

package aarch64-apple-darwin arm64
package x86_64-apple-darwin intel

rm -rf "$STAGE"

echo "==> 完成，产物："
ls -lh "$OUT"/*.dmg
echo
echo "校验架构："
for d in "$OUT"/*.dmg; do
  printf '  %s: ' "$(basename "$d")"
  # 从 DMG 里取出二进制看架构（卷名含空格，取到行尾而非按空格截断）
  info=$(hdiutil attach -nobrowse -noautoopen "$d" 2>/dev/null | awk '/\/Volumes\//{sub(/^.*(\/Volumes\/)/,"/Volumes/"); print; exit}')
  if [ -n "$info" ] && [ -f "$info/Mole.app/Contents/MacOS/mole" ]; then
    lipo -info "$info/Mole.app/Contents/MacOS/mole" 2>/dev/null || file "$info/Mole.app/Contents/MacOS/mole"
    hdiutil detach "$info" >/dev/null 2>&1
  else
    echo "（无法挂载校验）"
  fi
done
