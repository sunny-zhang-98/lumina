#!/usr/bin/env bash
# 统计某管理者清单里的代码行数。
# 用法:
#   bash scripts/manager-lines.sh sop            # 四区汇总 + 合计
#   bash scripts/manager-lines.sh sop core       # 只看核心区，逐文件列出
#   bash scripts/manager-lines.sh sop all -v     # 全部逐文件列出
set -euo pipefail

MGR="${1:?用法: bash $0 <manager> [core|storage|api|frontend|all] [-v]}"
YML="doc/managers/${MGR}.yaml"
[[ -f "$YML" ]] || { echo "找不到 $YML" >&2; exit 1; }

# 结构校验走独立脚本，失败则不统计。
python3 scripts/check-managers.py "$MGR"

FILTER="${2:-all}"
VERBOSE=0
[[ "${3:-}" == "-v" ]] && VERBOSE=1

declare -A LINES COUNT

print_cat() {
  local cat="$1"
  local n="${LINES[$cat]:-0}"
  local c="${COUNT[$cat]:-0}"
  printf "%-10s %4d 个文件  %6d 行\n" "$cat" "$c" "$n"
}

# 只解析 files 段（约定 files 是最后一个顶层键）。
# awk 输出 "category|path"，category 由 2 空格缩进的键维护。
while IFS='|' read -r cat path; do
  path="${path//$'\r'/}"
  [[ -z "$cat" || -z "$path" ]] && continue
  if [[ "$FILTER" != "all" && "$cat" != "$FILTER" ]]; then
    continue
  fi
  if [[ ! -f "$path" ]]; then
    echo "⚠ 不存在: $path" >&2
    continue
  fi
  n=$(wc -l < "$path" | tr -d ' ')
  if [[ "$VERBOSE" == 1 ]]; then
    printf "  %-9s %6d  %s\n" "$cat" "$n" "$path"
  fi
  LINES[$cat]=$(( ${LINES[$cat]:-0} + n ))
  COUNT[$cat]=$(( ${COUNT[$cat]:-0} + 1 ))
done < <(awk '
  /^files:/ { in_files=1; next }
  in_files && /^  [a-z]+:/ { cat=$1; sub(/:$/, "", cat); next }
  in_files && /^    - / { sub(/^    - /, ""); print cat "|" $0 }
' "$YML")

echo "== ${MGR} =="
if [[ "$FILTER" != "all" ]]; then
  print_cat "$FILTER"
else
  total_l=0
  total_c=0
  for c in core storage api frontend; do
    print_cat "$c"
    total_l=$(( total_l + ${LINES[$c]:-0} ))
    total_c=$(( total_c + ${COUNT[$c]:-0} ))
  done
  printf "%-10s %4d 个文件  %6d 行\n" "合计" "$total_c" "$total_l"
fi
