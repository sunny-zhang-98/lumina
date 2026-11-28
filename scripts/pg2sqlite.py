#!/usr/bin/env python3
"""把本地 PostgreSQL 的数据搬到 SQLite。

项目已放弃 PG，只跑 SQLite。这是一次性搬运脚本。

思路：
  psql 的 `\\copy` 把每张表导成 CSV（CSV 对反斜杠 / 引号 / 换行都无歧义，
  不像 `format('%L')` 遇到反斜杠会吐 `E'...'`，SQLite 不认）。
  再用 Python 标准库 csv 读回、sqlite3 写入 —— 零第三方依赖。

表结构不在这里建：目标库由程序自己的迁移建好，本脚本只灌数据。

用法：
  python3 scripts/pg2sqlite.py              # 正式搬
  python3 scripts/pg2sqlite.py --dry-run    # 只统计行数，不写库
"""

from __future__ import annotations

import csv
import os
import sqlite3
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

# messages.content 是整段对话正文，单条超过 csv 默认的 128KB 上限。
csv.field_size_limit(1 << 30)

ROOT = Path(__file__).resolve().parent.parent
DB_PATH = Path(
    os.environ.get("LUMINA_DB", Path.home() / ".local/share/lumina/lumina.db")
)
DRY = "--dry-run" in sys.argv


def pg_url() -> str:
    url = os.environ.get("DATABASE_URL", "")
    if not url:
        env = ROOT / ".env"
        if env.exists():
            for line in env.read_text().splitlines():
                if line.startswith("DATABASE_URL="):
                    url = line.split("=", 1)[1].strip()
                    break
    if not url:
        sys.exit("找不到 PostgreSQL 连接串：设 DATABASE_URL 或在 .env 里写一行")
    return url


# ── 每张表：(表名, 目标列, PG 侧 SELECT 表达式, 排序) ──────────────────────
#
# PG 的选择列顺序必须与 `目标列` 一致。
# 时间戳统一 `to_char(... AT TIME ZONE 'UTC', ...)` 转成 sqlx 写 SQLite 的
# 格式（RFC3339 / UTC / 微秒），否则读回来 chrono 会解析失败。
# 旧库多出来的列（role_id / registered_at / tool）直接不选；
# 新库多出来的列（sop_name / step_id）在 Python 侧补 None。

TS = "to_char({c} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"+00:00\"')"

TABLES: list[tuple[str, list[str], list[str], str]] = [
    (
        "sessions",
        [
            "id", "title", "state_selection", "trust_level", "mode_id",
            "active_branch_id", "win_from", "win_summarize",
            "sop_name", "step_id", "created_at", "updated_at",
        ],
        [
            "id", "title::text", "state_selection::text", "trust_level", "mode_id",
            "active_branch_id", "win_from", "win_summarize",
            "NULL", "NULL",                       # 旧库没有，补空
            TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "created_at",
    ),
    (
        "branches",
        ["id", "session_id", "fork_at", "created_at"],
        ["id", "session_id", "fork_at", TS.format(c="created_at")],
        "created_at",
    ),
    (
        "messages",
        [
            "id", "session_id", "role", "content", "role_id", "model_id",
            "action", "compress_summary", "summarize_text", "branch",
            "input_tokens", "output_tokens",
            "cache_read_input_tokens", "cache_creation_input_tokens",
            "created_at",
        ],
        [
            "id", "session_id", "role", "content::text", "role_id", "model_id",
            "action", "compress_summary::text", "summarize_text::text", "branch",
            "input_tokens", "output_tokens",
            "cache_read_input_tokens", "cache_creation_input_tokens",
            TS.format(c="created_at"),
        ],
        "created_at",
    ),
    (
        "instructions",
        ["id", "content", "note", "use_count", "last_used_at", "created_at", "updated_at"],
        [
            "id", "content::text", "note::text", "use_count",
            TS.format(c="last_used_at"), TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "id",
    ),
    (
        "plugins",
        # SQLite 没有 registered_at，丢弃。
        ["id", "plugin_id", "version", "protocol_version", "manifest", "last_seen_at", "updated_at"],
        [
            "id", "plugin_id", "version", "protocol_version", "manifest::text",
            TS.format(c="last_seen_at"), TS.format(c="updated_at"),
        ],
        "registered_at",
    ),
    (
        "policies",
        ["id", "name", "tool", "kind", "script", "created_at"],
        [
            "id", "name::text", "tool::text", "kind::text", "script::text",
            TS.format(c="created_at"),
        ],
        "created_at",
    ),
    (
        "policy_test_cases",
        # SQLite 没有 tool 列，丢弃。
        ["id", "policy_id", "params", "expect", "source", "created_at"],
        [
            "id", "policy_id", "params::text", "expect::text", "source::text",
            TS.format(c="created_at"),
        ],
        "created_at",
    ),
    (
        "flow_frames",
        # SQLite 没有 role_id，丢弃。
        ["id", "session_id", "step_id", "payload", "created_at"],
        [
            "id", "session_id", "step_id", "payload::text", TS.format(c="created_at"),
        ],
        "id",
    ),
    (
        "lua_tools",
        [
            "id", "name", "chinese_name", "group", "description", "parameters",
            "script", "params_html", "result_html", "created_at", "updated_at",
        ],
        [
            "id", "name::text", "chinese_name::text", '"group"::text', "description::text",
            "parameters::text", "script::text", "params_html::text", "result_html::text",
            TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "created_at",
    ),
    (
        "exp_ideas",
        ["id", "content", "created_at", "updated_at"],
        ["id", "content::text", TS.format(c="created_at"), TS.format(c="updated_at")],
        "id",
    ),
    (
        "exp_goals",
        [
            "id", "title", "description", "status", "parent_id", "time_cost",
            "money_cost", "expected_value", "urgency", "importance", "difficulty",
            "created_at", "updated_at",
        ],
        [
            "id", "title::text", "description::text", "status::text", "parent_id",
            "time_cost", "money_cost", "expected_value",
            "urgency", "importance", "difficulty",
            TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "id",
    ),
    (
        "exp_goal_deps",
        ["goal_id", "depends_on_id"],
        ["goal_id", "depends_on_id"],
        "goal_id, depends_on_id",
    ),
    (
        "exp_conclusions",
        ["id", "title", "description", "status", "goal_id", "created_at", "updated_at"],
        [
            "id", "title::text", "description::text", "status::text", "goal_id",
            TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "id",
    ),
    (
        "exp_conclusion_links",
        ["conclusion_id_from", "conclusion_id_to", "weight", "created_at", "updated_at"],
        [
            "conclusion_id_from", "conclusion_id_to", "weight",
            TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "conclusion_id_from, conclusion_id_to",
    ),
    (
        "exp_tags",
        ["id", "name"],
        ["id", "name::text"],
        "id",
    ),
    (
        "exp_conclusion_tags",
        ["conclusion_id", "tag_id"],
        ["conclusion_id", "tag_id"],
        "conclusion_id, tag_id",
    ),
    (
        "exp_capitals",
        ["id", "title", "description", "status", "created_at", "updated_at"],
        [
            "id", "title::text", "description::text", "status::text",
            TS.format(c="created_at"), TS.format(c="updated_at"),
        ],
        "id",
    ),
]


def export_csv(url: str, select_cols: list[str], table: str, order: str, out: Path) -> None:
    """用 `\\copy` 把一张表导成 CSV。

    `\\copy` 是 psql 的元命令，必须走 `-c`，且子句写成
    `\\copy (SELECT ...) TO STDOUT WITH (FORMAT csv)`。
    """
    cols = ", ".join(select_cols)
    # `NULL '\N'`：让 NULL 导出成反斜杠-N（其余字符原样），
    # 好和空字符串 `""` 区分开 —— 二者在业务上不是一回事，
    # 比如 instructions.note 是 NOT NULL，空串合法但 NULL 会撞约束。
    meta = (
        f"\\copy (SELECT {cols} FROM {table} ORDER BY {order}) "
        f"TO STDOUT WITH (FORMAT csv, NULL '\\N')"
    )
    with out.open("wb") as fh:
        proc = subprocess.run(
            ["psql", url, "-v", "ON_ERROR_STOP=1", "-c", meta],
            stdout=fh,
            stderr=subprocess.PIPE,
        )
    if proc.returncode != 0:
        sys.exit(f"导出 {table} 失败：{proc.stderr.decode(errors='replace')}")


def coerce(v: str):
    """导出时 NULL 被写成 `\\N`，只有它转 None；空字符串保持原样。"""
    return None if v == "\\N" else v


# ── UUID 列必须写成 16 字节二进制 ───────────────────────────────────────
#
# 表里声明是 `uuid_text`，但程序用 SeaORM 的 `Uuid` 类型读，它按 **16 字节
# 二进制**解码（`expected 16 bytes, found 36`）。所以这些列不能存 36 字符
# 文本，必须先 `uuid.UUID(s).bytes` 转成 blob。
#
# 键是表名，值是该表所有 uuid 列。
UUID_COLS: dict[str, set[str]] = {
    "sessions": {"id", "mode_id", "active_branch_id", "step_id"},
    "branches": {"id", "session_id", "fork_at"},
    "messages": {"id", "session_id", "role_id", "branch"},
    "plugins": {"id"},
    "policies": {"id"},
    "policy_test_cases": {"id", "policy_id"},
    "flow_frames": {"session_id", "step_id"},
    "lua_tools": {"id"},
}


def to_blob(table: str, dst_cols: list[str], row: tuple) -> tuple:
    """把该行的 uuid 列从 36 字符文本转成 16 字节 blob。"""
    cols = UUID_COLS.get(table)
    if not cols:
        return row
    out = list(row)
    for i, name in enumerate(dst_cols):
        if name in cols and out[i]:
            # PG 的 uuid 列不会有空串，但保险：空串按 NULL 处理。
            out[i] = uuid.UUID(out[i]).bytes
    return tuple(out)


def main() -> None:
    url = pg_url()
    if not DB_PATH.exists():
        sys.exit(f"目标库不存在：{DB_PATH}（先跑一次程序建表）")

    # 关掉外键检查：旧库存在子女表插入顺序无法保证的情况
    # （比如 exp_goal_deps 引用的 goal 已插，但 SQLite 的连接状态有延迟），
    # 全部插完后再统一校验。迁移场景下这是标准做法。
    conn = sqlite3.connect(DB_PATH)
    conn.execute("PRAGMA foreign_keys = OFF")
    total = 0

    # 先清空目标库。重跑时避免主键冲突，也保证每次都是从零开始。
    # 逆序删（TABLES 是父表在前），减少无意义的外键抖动。
    if not DRY:
        for table, _, _, _ in reversed(TABLES):
            conn.execute(f"DELETE FROM {table}")
        conn.commit()

    with tempfile.TemporaryDirectory() as td:
        for table, dst_cols, sel_cols, order in TABLES:
            csv_path = Path(td) / f"{table}.csv"
            export_csv(url, sel_cols, table, order, csv_path)

            with csv_path.open(newline="", encoding="utf-8") as fh:
                rows = [
                    to_blob(table, dst_cols, tuple(coerce(c) for c in r))
                    for r in csv.reader(fh)
                ]

            n = len(rows)
            total += n
            print(f"  {table:<24} {n}")

            if DRY or n == 0:
                continue

            placeholders = ",".join("?" * len(dst_cols))
            collist = ",".join(f'"{c}"' for c in dst_cols)
            sql = f"INSERT INTO {table}({collist}) VALUES ({placeholders})"
            # 整表一个事务：失败则该表不落任何行。
            conn.execute("BEGIN")
            try:
                conn.executemany(sql, rows)
                conn.commit()
            except Exception:
                conn.rollback()
                raise

    if not DRY:
        # 全插完再开外键检查一遍，确认没有悬挂引用。
        bad = conn.execute("PRAGMA foreign_key_check").fetchall()
        if bad:
            conn.close()
            sys.exit(f"❌ 外键校验失败，共 {len(bad)} 处悬挂引用：{bad[:5]}")

    conn.close()
    print()
    if DRY:
        print(f"（dry-run）共 {total} 行，未写入。")
    else:
        print(f"✅ 完成，共 {total} 行 → {DB_PATH}")


if __name__ == "__main__":
    main()
