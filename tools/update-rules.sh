#!/usr/bin/env bash
#
# 只更新规则，不重编译整个软件。
#
#   ./tools/update-rules.sh                 # 拉上游，列出上游有、本地没有的清理目标
#   ./tools/update-rules.sh --install       # 把当前 rules.json 装成用户覆盖（立即生效）
#   ./tools/update-rules.sh --uninstall     # 删掉用户覆盖，回到随包发布的那份
#   ./tools/update-rules.sh --bump 1.78.0   # 确认对齐后推进版本号
#   ./tools/update-rules.sh --validate      # 只校验 rules.json 是否合法
#
# 原理：清理目标与维护命令都写在 rules.json 里，app 启动时读取。
# 换掉这个文件就生效，二进制不用动。
#
set -uo pipefail
cd "$(dirname "$0")/.."

RULES="rules.json"
UPSTREAM_DIR=".upstream/mole"
REPO="https://github.com/tw93/mole.git"
USER_DIR="$HOME/.config/mole"
USER_RULES="$USER_DIR/rules.json"

red()  { printf '\033[31m%s\033[0m\n' "$*"; }
grn()  { printf '\033[32m%s\033[0m\n' "$*"; }
yel()  { printf '\033[33m%s\033[0m\n' "$*"; }
dim()  { printf '\033[2m%s\033[0m\n' "$*"; }

need_rules() {
  if [ ! -f "$RULES" ]; then
    red "找不到 ${RULES}，请在仓库根目录运行"
    exit 1
  fi
}

validate() {
  need_rules
  if python3 -c "import json,sys; json.load(open('$RULES'))" 2>/dev/null; then
    local n m
    n=$(python3 -c "import json;print(len(json.load(open('$RULES')).get('clean',[])))")
    m=$(python3 -c "import json;print(len(json.load(open('$RULES')).get('optimize',[])))")
    grn "✓ $RULES 合法：清理目标 $n 条，维护任务 $m 条"
    return 0
  else
    red "✗ $RULES 不是合法 JSON"
    python3 -c "import json; json.load(open('$RULES'))" 2>&1 | tail -3
    return 1
  fi
}

case "${1:-}" in
  --validate)
    validate
    exit $?
    ;;

  --install)
    validate || exit 1
    mkdir -p "$USER_DIR"
    cp "$RULES" "$USER_RULES"
    grn "✓ 已安装到 $USER_RULES"
    dim "  下次启动 Mole 就会用这份规则，二进制没有改动。"
    dim "  想撤销：./tools/update-rules.sh --uninstall"
    exit 0
    ;;

  --uninstall)
    if [ -f "$USER_RULES" ]; then
      rm -f "$USER_RULES"
      grn "✓ 已删除 ${USER_RULES}，回到随包发布的那份规则"
    else
      yel "没有用户覆盖文件，本来就是随包规则"
    fi
    exit 0
    ;;

  --bump)
    NEW="${2:-}"
    if [ -z "$NEW" ]; then
      red "用法: ./tools/update-rules.sh --bump 1.78.0"
      exit 1
    fi
    need_rules
    python3 - "$NEW" <<'PY'
import json, sys
p = "rules.json"
d = json.load(open(p))
old = d.get("version", "?")
d["version"] = sys.argv[1]
json.dump(d, open(p, "w"), ensure_ascii=False, indent=2)
open(p, "a").write("\n")
print(f"rules.json version: {old} → {sys.argv[1]}")
PY
    dim "别忘了同步 src/platform/upstream.rs 的 SYNCED_UPSTREAM 和 UPSTREAM.md"
    exit 0
    ;;
esac

# ---------------- 默认：比对上游 ----------------
validate || exit 1

echo
if [ ! -d "$UPSTREAM_DIR/.git" ]; then
  echo "==> 首次克隆上游（浅克隆）"
  mkdir -p .upstream
  git clone --depth 300 "$REPO" "$UPSTREAM_DIR" >/dev/null 2>&1 || {
    red "克隆失败，检查网络"; exit 1; }
else
  echo "==> 更新上游"
  git -C "$UPSTREAM_DIR" fetch --tags --depth 300 origin >/dev/null 2>&1 || true
fi

echo
echo "==> 上游有、本地 rules.json 里没有的清理路径"
echo

# 只看上游的清理脚本，且只取 $HOME 下的路径。
# 正则抓路径只能作为「候选」，注释里的英文散文、被引号截断的半截路径都要过滤掉。
export UP_PATHS
UP_PATHS=$(grep -rhoE '(\$\{?HOME\}?|~)/Library/[A-Za-z0-9._+ /-]*' \
             "$UPSTREAM_DIR/lib/clean" "$UPSTREAM_DIR/bin/clean.sh" 2>/dev/null \
           | sed -E 's|^\$\{?HOME\}?|~|; s|[[:space:]]+$||' \
           | sort -u || true)

python3 - "$RULES" <<'PY'
import json, re, sys, os

up = [l.strip() for l in os.environ.get("UP_PATHS", "").splitlines() if l.strip()]
rules = json.load(open(sys.argv[1]))
local = [c["path"] for c in rules.get("clean", [])]

# 这些是「卸载残余」的根目录，不是清理目标，出现在这里只会误导
NOISE = (
    "~/Library/Containers", "~/Library/Group Containers",
    "~/Library/LaunchAgents", "~/Library/LaunchDaemons",
    "~/Library/Mail", "~/Library/Mobile Documents", "~/Library/Preferences",
    "~/Library/CloudStorage", "~/Library/Application Scripts",
    "~/Library/HTTPStorages", "~/Library/Cookies",
    "~/Library/Saved Application State", "~/Library/WebKit",
    "~/Library/Application Support", "~/Library/Autosave Information",
    "~/Library/Calendars", "~/Library/Developer", "~/Library/Caches",
)

def noisy(p: str) -> bool:
    if p.endswith("."):
        return True
    # 注释里的散文：空格后面跟的是小写英文单词
    for m in re.finditer(r"\s+(\w+)", p):
        if m.group(1)[:1].islower():
            return True
    return False

up = [p for p in up if not noisy(p)]
up = sorted(set(up), key=len, reverse=True)

# 被引号或空格截断的路径是完整路径的前缀，丢掉短的那个
kept = [
    p for p in up
    if not any(q != p and (q.startswith(p + "/") or q.startswith(p + " ")) for q in up)
]

def covered(p: str, roots) -> bool:
    return any(p == r or p.startswith(r.rstrip("/") + "/") for r in roots)

missing = [p for p in kept if not covered(p, local) and not covered(p, NOISE)]
missing.sort()

if not missing:
    print("\033[32m  （没有遗漏，本地已覆盖上游全部清理路径）\033[0m")
else:
    for p in missing:
        print(f"  + {p}")
    print()
    print(f"\033[33m  共 {len(missing)} 条候选，需人工判断后再加进 {sys.argv[1]} 的 clean 数组：\033[0m")
    print('\033[2m  { "group": "UserCache", "name": "显示名", "path": "~/Library/...", "kind": "dir_contents", "note": "说明" }\033[0m')
PY

echo
echo "==> 上游维护动作（对照 optimize 数组）"
echo

# 上游把维护动作写成一堆 opt_* 函数，函数名比命令行本身稳定，用它做对照。
export UP_OPTS
UP_OPTS=$(grep -rhoE '^opt_[a-z0-9_]+\(\)' "$UPSTREAM_DIR/lib/optimize" 2>/dev/null \
          | sed -E 's/\(\)$//' | sort -u || true)

python3 - "$RULES" <<'PY'
import json, os, sys

up = [l.strip() for l in os.environ.get("UP_OPTS", "").splitlines() if l.strip()]
rules = json.load(open(sys.argv[1]))
have = " ".join(t.get("id", "") + " " + t.get("script", "") for t in rules.get("optimize", [])).lower()

def covered(fn: str) -> bool:
    name = fn[4:] if fn.startswith("opt_") else fn
    for tok in name.split("_"):
        if len(tok) >= 3 and tok in have:
            return True
    return False

miss = [f for f in up if not covered(f)]
print(f"\033[2m  上游共 {len(up)} 个维护动作，本地 rules.json 覆盖 {len(up) - len(miss)} 个\033[0m")
if miss:
    print()
    for f in miss:
        print(f"  + {f}")
    print()
    print(f"\033[33m  上面 {len(miss)} 个动作本版没有。需要哪个就把对应的命令写成一条 optimize 条目：\033[0m")
    print('\033[2m  { "id": "xxx", "title": "显示名", "detail": "说明", "script": "命令", "needs_admin": false, "note": "提示" }\033[0m')
    print("\033[2m  命令原文见 .upstream/mole/lib/optimize/tasks.sh\033[0m")
PY

echo
echo "==> 接下来"
cat <<'EOF'
  1. 上面的候选路径，判断是否需要加进 rules.json
  2. 改完跑一次校验：      ./tools/update-rules.sh --validate
  3. 装成用户覆盖：        ./tools/update-rules.sh --install
  4. 重开 Mole 即可看到效果（二进制没变）
  5. 确认对齐后推版本号：  ./tools/update-rules.sh --bump <新版本>
EOF
