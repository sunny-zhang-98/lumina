#!/usr/bin/env python3
"""逐文件查看某 domain 管理清单里每个文件的现状。

用法:
  python3 scripts/manager-status.py <域> [core|storage|api|frontend|all]
  python3 scripts/manager-status.py sop core -v
  python3 scripts/manager-status.py sop --json
  python3 scripts/manager-status.py --all
  python3 scripts/manager-status.py sop --only-bad

每个文件一行的字段:
  STATE  PATH  last_commit(short date)  +A/-D  说明

STATE 取值:
  ok       存在，工作区干净
  modified 存在，工作区有未提交改动 ( -v 看 diff 摘要 )
  staged   存在，改动已进 index
  untracked 存在但 git 未跟踪
  moved    清单路径不存在，--follow 找到前身并指向了新路径
  deleted  清单路径不存在，且找不到前身
  OK  等纯绿 = 无问题; modified/staged 为黄; 其余为红
"""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
MGR_DIR = ROOT / "doc" / "managers"
ZONES = ("core", "storage", "api", "frontend")


def git(*args: str) -> str:
    try:
        return subprocess.run(
            ["git", "-C", str(ROOT), *args],
            capture_output=True,
            text=True,
            check=False,
        ).stdout
    except OSError:
        return ""


def parse_files(name: str) -> list[tuple[str, str]]:
    """解析 doc/managers/<name>.yaml 的 files 段，返回 [(zone, path)]。"""
    import yaml  # 仓库已有 pyyaml（check-managers.py 用的）

    path = MGR_DIR / f"{name}.yaml"
    if not path.is_file():
        raise SystemExit(f"找不到 {path}")
    data = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
    files = data.get("files") or {}
    out: list[tuple[str, str]] = []
    for zone in ZONES:
        for p in files.get(zone) or []:
            out.append((zone, str(p)))
    return out


def last_commit(path: str) -> tuple[str, str, int, int]:
    """返回 (短哈希, 日期, 增行, 删行)。"""
    line = git("log", "-1", "--format=%h%x1f%ad%x1f%aN", "--date=short", "--", path).strip()
    if not line:
        return "", "", 0, 0
    parts = line.split("\x1f")
    h, d = parts[0], parts[1]
    numstat = git("log", "-1", "--numstat", "--format=", "--", path).strip()
    add = rem = 0
    for l in numstat.splitlines():
        f = l.split("\t")
        if len(f) == 3:
            try:
                add += int(f[0])
            except ValueError:
                pass
            try:
                rem += int(f[1])
            except ValueError:
                pass
    return h, d, add, rem


def worktree_state(path: str) -> str:
    p = ROOT / path
    if not p.exists():
        return "missing"
    out = git("status", "--porcelain", "--", path)
    if not out.strip():
        return "clean"
    # 取首字符
    code = out.splitlines()[0][:2]
    if code[0] == "?":
        return "untracked"
    if code[0] not in (" ", "?"):
        return "staged"
    return "modified"


def resolve_missing(name: str, path: str) -> tuple[str, str]:
    """清单路径不存在时，尝试找前身。返回 (state, 说明)。"""
    # 1. 是否被删除
    log = git("log", "-1", "--format=%h %ad", "--date=short", "--diff-filter=D", "--", path).strip()
    if log:
        return "deleted", f"删除于 {log}"
    # 2. 是否被改名（--follow 找历史上的名字）
    out = git("log", "--follow", "--name-status", "--format=%H", "-1", "--", path)
    for line in out.splitlines():
        if line.startswith("R") and "\t" in line:
            parts = line.split("\t")
            if len(parts) == 3:
                return "moved", f"已改名 → {parts[2]}"
    # 3. 从未在 git 出现过
    return "deleted", "git 中无记录"


def diff_summary(path: str) -> str:
    out = git("diff", "--stat", "--", path).strip()
    return out.splitlines()[-1] if out else ""


def collect(domains: list[str], zone_filter: str, verbose: bool, only_bad: bool):
    rows = []
    for name in domains:
        for zone, path in parse_files(name):
            if zone_filter != "all" and zone != zone_filter:
                continue
            if worktree_state(path) == "missing":
                state, note = resolve_missing(name, path)
                h, d, add, rem = last_commit(path) if state == "deleted" else ("", "", 0, 0)
            else:
                st = worktree_state(path)
                state = {"clean": "ok", "modified": "modified",
                         "staged": "staged", "untracked": "untracked"}[st]
                h, d, add, rem = last_commit(path)
                note = diff_summary(path) if verbose and state == "modified" else ""

            if only_bad and state in ("ok",):
                continue

            rows.append({
                "domain": name, "zone": zone, "path": path, "state": state,
                "commit": h, "date": d, "add": add, "rem": rem, "note": note,
            })
    return rows


def render_text(rows) -> str:
    color = {"ok": "", "modified": "33", "staged": "33", "untracked": "33",
             "moved": "31", "deleted": "31"}
    lines = []
    for r in rows:
        tag = r["state"]
        c = color.get(tag, "0")
        stat = f"+{r['add']}/-{r['rem']}" if (r["add"] or r["rem"]) else "   "
        commit = f"{r['commit']} {r['date']}" if r["commit"] else "-"
        line = (
            f"\033[{c}m{tag:<10}\033[0m {r['zone']:<9} "
            f"{r['path']:<42} {commit:<14} {stat:<8} {r['note']}"
        )
        lines.append(line)
    # 汇总
    from collections import Counter
    cnt = Counter(r["state"] for r in rows)
    summary = "  ".join(f"{k}={v}" for k, v in cnt.most_common())
    lines.append("")
    lines.append(f"合计 {len(rows)} 个文件：{summary}")
    return "\n".join(lines)


def render_log(domains: list[str], zone_filter: str, limit: int) -> str:
    """某个域（或某分区）的提交历史：一次提交一行，聚合该域下所有文件的改动。"""
    paths: list[str] = []
    for name in domains:
        for zone, path in parse_files(name):
            if zone_filter != "all" and zone != zone_filter:
                continue
            paths.append(path)
    if not paths:
        return "（该范围内没有文件）"

    out = git(
        "log", f"-{limit}", "--format=%h%x1f%ad%x1f%aN%x1f%s", "--date=short",
        "--", *paths,
    ).strip()
    if not out:
        return f"（{', '.join(domains)} 的 {zone_filter} 区没有提交历史）"

    lines = []
    commits = []
    for l in out.splitlines():
        parts = l.split("\x1f")
        if len(parts) != 4:
            continue
        h, d, author, subject = parts
        commits.append(h)
        lines.append(f"{h} {d} {author}  {subject}")
    return "\n".join(lines)


def main() -> int:
    argv = sys.argv[1:]
    args = [a for a in argv if not a.startswith("--")]
    flags = [a for a in argv if a.startswith("--")]

    all_domains = sorted(p.stem for p in MGR_DIR.glob("*.yaml"))
    if "--all" in flags:
        domains = all_domains
    elif args:
        domains = [args[0]]
    else:
        print("用法: python3 scripts/manager-status.py <域> [core|storage|api|frontend|all] [-v]", file=sys.stderr)
        return 1

    zone_filter = "all"
    for a in args[1:]:
        if a in ZONES:
            zone_filter = a
    verbose = "-v" in flags
    only_bad = "--only-bad" in flags

    if "--log" in flags:
        limit = 20
        for a in args:
            if a.isdigit():
                limit = int(a)
        print(render_log(domains, zone_filter, limit))
        return 0

    rows = collect(domains, zone_filter, verbose, only_bad)

    if "--json" in flags:
        print(json.dumps(rows, ensure_ascii=False, indent=2))
    else:
        print(render_text(rows))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
