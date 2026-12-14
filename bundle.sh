#!/usr/bin/env bash
#
# 打包标准 macOS .app Bundle。
#
#   ./bundle.sh            # 当前架构
#   ./bundle.sh universal  # 若已 rustup target add x86_64-apple-darwin，则合并为通用二进制
#
# 产物：dist/Mole.app
#
set -euo pipefail
cd "$(dirname "$0")"

APP_NAME="Mole"
BIN_NAME="mole"
BUNDLE_ID="dev.mole.rs"
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"
DIST="dist"
APP="$DIST/$APP_NAME.app"
UNIVERSAL="${1:-native}"

echo "==> 构建 $APP_NAME $VERSION ($UNIVERSAL)"

if [ "$UNIVERSAL" = "universal" ]; then
  if ! rustup target list --installed | grep -q "x86_64-apple-darwin"; then
    echo "缺少 x86_64 目标，先执行：rustup target add x86_64-apple-darwin" >&2
    exit 1
  fi
  cargo build --release --target aarch64-apple-darwin
  cargo build --release --target x86_64-apple-darwin
  mkdir -p "$DIST"
  lipo -create \
    "target/aarch64-apple-darwin/release/$BIN_NAME" \
    "target/x86_64-apple-darwin/release/$BIN_NAME" \
    -output "$DIST/$BIN_NAME-universal"
  BIN_SRC="$DIST/$BIN_NAME-universal"
else
  cargo build --release
  BIN_SRC="target/release/$BIN_NAME"
fi

echo "==> 组装 bundle"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$BIN_SRC" "$APP/Contents/MacOS/$BIN_NAME"
chmod +x "$APP/Contents/MacOS/$BIN_NAME"

# 规则文件：清理目标与维护命令，替换它即可跟上游，不必重新编译
cp rules.json "$APP/Contents/Resources/rules.json"

sed -e "s|<string>0\.1\.0</string>|<string>$VERSION</string>|g" \
    -e "s|<string>dev\.mole\.rs</string>|<string>$BUNDLE_ID</string>|g" \
    Info.plist > "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

# 图标：优先用 assets 里已生成的，否则现场画一个
mkdir -p assets
if [ ! -f "assets/AppIcon.icns" ]; then
  echo "==> 生成应用图标"
  python3 tools/make_icon.py build
  iconutil -c icns build/AppIcon.iconset -o assets/AppIcon.icns
fi
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"

# 临时签名：让 TCC（完全磁盘访问、废纸篓）能稳定记住这个 app 的身份
echo "==> 临时签名"
codesign --force --deep --sign - "$APP" 2>/dev/null || \
  echo "    （签名跳过，未安装 Xcode 命令行工具时属正常）"

echo "==> 完成：$APP"
du -sh "$APP" | awk '{print "    体积：" $1}'
echo
echo "运行：open \"$APP\""
echo "首次使用请到 系统设置 › 隐私与安全性 › 完全磁盘访问权限 中勾选 Mole。"
