#!/usr/bin/env python3
"""检查某会话的 tool_use / tool_result 配对是否合法。

API 硬性要求：assistant 消息里的每个 tool_use，都必须在下一条 user 消息中
有对应的 tool_result 块（按 id 配对）。缺了 → 400
"tool_use ids were found without tool_result blocks immediately after"。

用法:
    python3 scripts/check_tool_pairs.py <session_id> [db_path]
    python3 scripts/check_tool_pairs.py 8690a4cf-1385-4762-93fc-3e3e44bfb2f0
"""
import json
import sqlite3
import sys
from collections import defaultdict
from pathlib import Path

DEFAULT_DB = Path.home() / ".local" / "share" / "lumina" / "lumina.db"


def uuid_blob(session_id: str) -> bytes:
    return bytes.fromhex(session_id.replace("-", ""))


def blocks(content: str):
    try:
        v = json.loads(content)
        return v if isinstance(v, list) else []
    except json.JSONDecodeError:
        return []


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    session_id = sys.argv[1]
    db_path = Path(sys.argv[2]) if len(sys.argv) > 2 else DEFAULT_DB

    conn = sqlite3.connect(str(db_path))
    conn.row_factory = sqlite3.Row
    rows = conn.execute(
        """SELECT rowid, id, role, action, content
           FROM messages
           WHERE session_id = ?
           ORDER BY rowid""",
        (uuid_blob(session_id),),
    ).fetchall()
    print(f"会话 {session_id}: {len(rows)} 条消息 (db: {db_path})")

    # ── 逐条扫：assistant 里的 tool_use 记下来，紧接着的 user 里必须有对应 result。
    pending_uses: list[str] = []          # 上一个 assistant 的 tool_use id 列表
    results_by_use: dict[str, int] = {}   # tool_use_id -> result 所在 rowid

    problems: list[str] = []

    def flush_pending(reason: str) -> None:
        nonlocal pending_uses
        for tid in pending_uses:
            if tid not in results_by_use:
                problems.append(
                    f"❌ tool_use id={tid} 没有紧跟的 tool_result（{reason}）"
                )
        pending_uses = []

    for i, row in enumerate(rows):
        m = dict(row)
        rblocks = blocks(m["content"])
        if m["role"] == "assistant":
            # 上一个 assistant 的 use 还没被消化，就被新 assistant 顶掉 → 断配
            if pending_uses:
                flush_pending(f"被下一条 assistant(rowid={m['rowid']}) 打断")
            use_ids = [b.get("id") for b in rblocks if b.get("type") == "tool_use"]
            if use_ids:
                pending_uses = use_ids
        elif m["role"] == "user":
            result_ids = [
                b.get("tool_use_id") for b in rblocks if b.get("type") == "tool_result"
            ]
            if pending_uses:
                missing = [t for t in pending_uses if t not in result_ids]
                if missing:
                    problems.append(
                        f"❌ rowid={m['rowid']} 这条 user 没带上紧前 assistant 的 "
                        f"tool_result: {missing}"
                    )
                    for t in missing:
                        results_by_use.setdefault(t, -1)
                pending_uses = []
    if pending_uses:
        flush_pending("到会话末尾都没等到 result")

    if not problems:
        print("✅ 配对完全合法")
    else:
        print("\n".join(problems))

    # 顺带报告一下消息内容里行号（出站序列序号——大致对应，不含渲染）
    print("\n── 概览 ──")
    from collections import Counter
    c = Counter(r["role"] for r in rows)
    print(f"role 分布: {dict(c)}")
    actions = Counter(r["action"] for r in rows if r["action"])
    if actions:
        print(f"action 分布: {dict(actions)}")
    else:
        print("action: 全 NULL")

    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
