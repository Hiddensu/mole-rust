#!/usr/bin/env bash
#
# 跟随上游 tw93/mole 的版本演进。
#
#   ./tools/sync-upstream.sh            # 拉取上游，列出「当前对齐版本之后」的全部变更
#   ./tools/sync-upstream.sh --tags     # 只看上游 tag 列表
#   ./tools/sync-upstream.sh --bump 1.80.0
#                                       # 确认已同步后，把 SYNCED_UPSTREAM 推到新版本
#
set -euo pipefail
cd "$(dirname "$0")/.."

UPSTREAM_DIR=".upstream/mole"
REPO="https://github.com/tw93/mole.git"
SRC="src/platform/upstream.rs"

LOCAL_VERSION="$(grep -m1 'pub const SYNCED_UPSTREAM' "$SRC" | sed -E 's/.*"(.*)".*/\1/')"

if [ "${1:-}" = "--bump" ]; then
  NEW="${2:?用法: --bump <version>，例如 --bump 1.80.0}"
  sed -i '' -E "s|pub const SYNCED_UPSTREAM: &str = \".*\";|pub const SYNCED_UPSTREAM: \&str = \"$NEW\";|" "$SRC"
  echo "SYNCED_UPSTREAM: $LOCAL_VERSION → $NEW"
  echo "别忘了在 UPSTREAM.md 的对照表里补一行。"
  exit 0
fi

echo "==> 当前对齐版本：V$LOCAL_VERSION"

if [ ! -d "$UPSTREAM_DIR/.git" ]; then
  echo "==> 首次克隆上游（浅克隆）"
  mkdir -p .upstream
  git clone --depth 300 "$REPO" "$UPSTREAM_DIR"
else
  echo "==> 更新上游"
  git -C "$UPSTREAM_DIR" fetch --tags --depth 300 origin
fi

if [ "${1:-}" = "--tags" ]; then
  echo
  echo "==> 上游最近的 macOS 版本 tag"
  git -C "$UPSTREAM_DIR" tag --list 'V*' --sort=-v:refname | grep -v windows | head -15 || true
  exit 0
fi

BASE="V$LOCAL_VERSION"
if ! git -C "$UPSTREAM_DIR" rev-parse "$BASE" >/dev/null 2>&1; then
  echo "!! 本地没有 tag ${BASE}，退化为与全部历史比较" >&2
  BASE="$(git -C "$UPSTREAM_DIR" rev-list --max-parents=0 HEAD | tail -1)"
fi

echo
echo "==> 上游新 tag（$BASE 之后）"
git -C "$UPSTREAM_DIR" tag --list 'V*' --sort=v:refname | awk -v b="$BASE" '
  { v=$0; sub(/^V/,"",v); split(v,a,"."); split(bv,b,"."); }
  BEGIN { bv="'"${LOCAL_VERSION}"'"; split(bv,b,".") }
  {
    if (a[1]>b[1] || (a[1]==b[1] && a[2]>b[2]) || (a[1]==b[1] && a[2]==b[2] && a[3]>b[3])) print "  " $0
  }' | grep -v windows | head -20 || true

echo
echo "==> 变更提交（最近 40 条）"
git -C "$UPSTREAM_DIR" log --oneline --no-decorate "$BASE..origin/main" 2>/dev/null | head -40 || \
  git -C "$UPSTREAM_DIR" log --oneline --no-decorate "$BASE..HEAD" | head -40 || true

echo
echo "==> 受影响的实现文件（上游侧）"
git -C "$UPSTREAM_DIR" diff --stat "$BASE..origin/main" -- bin lib cmd 2>/dev/null | tail -25 \
  || true

echo
echo "==> 对照检查清单"
cat <<'EOF'
  1. 逐条读上面的 changelog，判断属于哪个模块：
       clean/uninstall/analyze/optimize/status  → 本仓库 src/core/* 与 src/ui/*
  2. 对照 UPSTREAM.md 的「模块映射表」找到要改的 Rust 文件
  3. 若上游新增了子命令（如 purge / installer / slim），
     在 UPSTREAM.md 的「未移植能力」里挪到「已移植」并补实现
  4. 更新 src/platform/upstream.rs 的 SYNCED_UPSTREAM：
       ./tools/sync-upstream.sh --bump <新版本>
  5. cargo build && ./bundle.sh 验证
EOF
