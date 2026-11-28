#!/usr/bin/env bash
# ── 把本地 PostgreSQL 的数据搬到 SQLite ──────────────────────────────────
#
# 一次性脚本：项目已放弃 PG，只跑 SQLite。这里把老库 data 搬过去。
#
# 设计要点：
#   - 目标库的表结构由程序自己的迁移建好，本脚本**不建表**，只灌数据
#   - 用 `format('INSERT ...', ...)` 在 PG 侧生成 SQL 字面量：
#       `%L` 会正确处理单引号转义与 NULL，SQLite 的字面量语法与 PG 一致
#   - 时间戳在 PG 侧用 `to_char(... AT TIME ZONE 'UTC', '...T...US+00:00')`
#     转成 sqlx 写 SQLite 时的格式（RFC3339 / UTC），否则读回来会解析失败
#   - JSONB 列 `::text` 直接当字符串搬；`\\u0000` 必须清掉，
#     SQLite 的 TEXT 不接受 NUL
#   - 列差异在 SELECT 里摆平（见各表注释），不是每张表都 `SELECT *`
#
# 用法：
#   ./scripts/pg2sqlite.sh              # 正式搬
#   ./scripts/pg2sqlite.sh --dry-run    # 只打印每张表会插入多少行，不写库
#
# 前置：
#   - PG 可从本地连上（读 .env 的 DATABASE_URL，或设 PGHOST/PGUSER/...）
#   - 目标 SQLite 库已由程序启动建好表（跑过一次 `cargo run` 即可）

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

DB_PATH="${LUMINA_DB:-$HOME/.local/share/lumina/lumina.db}"
DRY=0
[ "${1:-}" = "--dry-run" ] && DRY=1

# 连接串：优先用环境变量，其次 .env
if [ -z "${PGHOST:-}" ]; then
  DU="${DATABASE_URL:-}"
  if [ -z "$DU" ] && [ -f "$ROOT/.env" ]; then
    DU="$(grep -E '^DATABASE_URL=' "$ROOT/.env" | head -1 | cut -d= -f2-)"
  fi
  if [ -n "$DU" ]; then
    export PGURL="$DU"
  else
    echo "找不到 PostgreSQL 连接串：设 DATABASE_URL 或 .env 里写一行" >&2
    exit 1
  fi
fi

[ -f "$DB_PATH" ] || { echo "目标库不存在：$DB_PATH（先跑一次程序建表）" >&2; exit 1; }

PSQL=(psql "$PGURL" -v ON_ERROR_STOP=1 -tAq)

# 时间戳统一转成 sqlx 写 SQLite 的格式（UTC + 微秒 + +00:00）。
# `%%` 是 format() 里的转义，最终生成 `%L` 或 `%s`。
ts() { echo "to_char($1 AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"+00:00\"')"; }

# 文本列：JSONB / text 统一 ::text。PG 的 text 本身不允许 NUL，无需清洗。
txt() { echo "$1::text"; }

# ── 每张表的搬运定义 ────────────────────────────────────────────────────
#
# 约定：函数体只负责 `echo` 出 SELECT 语句，由 run_table 负责拼 INSERT。
# SELECT 的列顺序必须与 SQLite 表的列顺序一致。

sql_sessions() {
  cat <<SQL
SELECT format(
  'INSERT INTO sessions(id,title,state_selection,trust_level,mode_id,active_branch_id,win_from,win_summarize,sop_name,step_id,created_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L);',
  id,
  $(txt title),
  $(txt state_selection),
  trust_level,
  mode_id,
  active_branch_id,
  win_from,
  win_summarize,
  NULL,                     -- sop_name：旧库没有，留空 = 纯对话会话
  NULL,                     -- step_id ：旧库没有，留空 = 还没开始推进
  $(ts created_at),
  $(ts updated_at)
)
FROM sessions ORDER BY created_at;
SQL
}

sql_branches() {
  cat <<SQL
SELECT format(
  'INSERT INTO branches(id,session_id,fork_at,created_at) VALUES (%L,%L,%L,%L);',
  id, session_id, fork_at, $(ts created_at)
)
FROM branches ORDER BY created_at;
SQL
}

sql_messages() {
  cat <<SQL
SELECT format(
  'INSERT INTO messages(id,session_id,role,content,role_id,model_id,action,compress_summary,summarize_text,branch,input_tokens,output_tokens,cache_read_input_tokens,cache_creation_input_tokens,created_at) VALUES (%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L);',
  id,
  session_id,
  role,
  $(txt content),
  role_id,
  model_id,
  action,
  $(txt compress_summary),
  $(txt summarize_text),
  branch,
  input_tokens,
  output_tokens,
  cache_read_input_tokens,
  cache_creation_input_tokens,
  $(ts created_at)
)
FROM messages ORDER BY created_at;
SQL
}

sql_instructions() {
  cat <<SQL
SELECT format(
  'INSERT INTO instructions(id,content,note,use_count,last_used_at,created_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L,%L);',
  id,
  $(txt content),
  $(txt note),
  use_count,
  $(ts last_used_at),
  $(ts created_at),
  $(ts updated_at)
)
FROM instructions ORDER BY id;
SQL
}

sql_plugins() {
  # SQLite 没有 registered_at，丢弃。
  cat <<SQL
SELECT format(
  'INSERT INTO plugins(id,plugin_id,version,protocol_version,manifest,last_seen_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L,%L);',
  id,
  plugin_id,
  version,
  protocol_version,
  $(txt manifest),
  $(ts last_seen_at),
  $(ts updated_at)
)
FROM plugins ORDER BY registered_at;
SQL
}

sql_policies() {
  cat <<SQL
SELECT format(
  'INSERT INTO policies(id,name,tool,kind,script,created_at) VALUES (%L,%L,%L,%L,%L,%L);',
  id, $(txt name), $(txt tool), $(txt kind), $(txt script), $(ts created_at)
)
FROM policies ORDER BY created_at;
SQL
}

sql_policy_test_cases() {
  # SQLite 没有 tool 列，丢弃。
  cat <<SQL
SELECT format(
  'INSERT INTO policy_test_cases(id,policy_id,params,expect,source,created_at) VALUES (%L,%L,%L,%L,%L,%L);',
  id, policy_id, $(txt params), $(txt expect), $(txt source), $(ts created_at)
)
FROM policy_test_cases ORDER BY created_at;
SQL
}

sql_flow_frames() {
  # SQLite 没有 role_id，丢弃。
  cat <<SQL
SELECT format(
  'INSERT INTO flow_frames(id,session_id,step_id,payload,created_at) VALUES (%L,%L,%L,%L,%L);',
  id, session_id, step_id, $(txt payload), $(ts created_at)
)
FROM flow_frames ORDER BY id;
SQL
}

sql_lua_tools() {
  cat <<SQL
SELECT format(
  'INSERT INTO lua_tools(id,name,chinese_name,"group",description,parameters,script,params_html,result_html,created_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L);',
  id,
  $(txt name), $(txt chinese_name), $(txt '"group"'), $(txt description),
  $(txt parameters), $(txt script), $(txt params_html), $(txt result_html),
  $(ts created_at), $(ts updated_at)
)
FROM lua_tools ORDER BY created_at;
SQL
}

sql_exp_ideas() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_ideas(id,content,created_at,updated_at) VALUES (%L,%L,%L,%L);',
  id, $(txt content), $(ts created_at), $(ts updated_at)
)
FROM exp_ideas ORDER BY id;
SQL
}

sql_exp_goals() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_goals(id,title,description,status,parent_id,time_cost,money_cost,expected_value,urgency,importance,difficulty,created_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L,%L);',
  id, $(txt title), $(txt description), $(txt status), parent_id,
  time_cost, money_cost, expected_value,
  urgency, importance, difficulty,
  $(ts created_at), $(ts updated_at)
)
FROM exp_goals ORDER BY id;
SQL
}

sql_exp_goal_deps() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_goal_deps(goal_id,depends_on_id) VALUES (%L,%L);',
  goal_id, depends_on_id
)
FROM exp_goal_deps ORDER BY goal_id, depends_on_id;
SQL
}

sql_exp_conclusions() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_conclusions(id,title,description,status,goal_id,created_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L,%L);',
  id, $(txt title), $(txt description), $(txt status), goal_id,
  $(ts created_at), $(ts updated_at)
)
FROM exp_conclusions ORDER BY id;
SQL
}

sql_exp_conclusion_links() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_conclusion_links(conclusion_id_from,conclusion_id_to,weight,created_at,updated_at) VALUES (%L,%L,%L,%L,%L);',
  conclusion_id_from, conclusion_id_to, weight,
  $(ts created_at), $(ts updated_at)
)
FROM exp_conclusion_links ORDER BY conclusion_id_from, conclusion_id_to;
SQL
}

sql_exp_tags() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_tags(id,name) VALUES (%L,%L);',
  id, $(txt name)
)
FROM exp_tags ORDER BY id;
SQL
}

sql_exp_conclusion_tags() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_conclusion_tags(conclusion_id,tag_id) VALUES (%L,%L);',
  conclusion_id, tag_id
)
FROM exp_conclusion_tags ORDER BY conclusion_id, tag_id;
SQL
}

sql_exp_capitals() {
  cat <<SQL
SELECT format(
  'INSERT INTO exp_capitals(id,title,description,status,created_at,updated_at) VALUES (%L,%L,%L,%L,%L,%L);',
  id, $(txt title), $(txt description), $(txt status),
  $(ts created_at), $(ts updated_at)
)
FROM exp_capitals ORDER BY id;
SQL
}

# 按外键依赖排序：父表在前，避免残留悬挂引用。
TABLES=(
  sessions branches messages instructions plugins policies
  policy_test_cases flow_frames lua_tools
  exp_ideas exp_goals exp_goal_deps exp_conclusions
  exp_conclusion_links exp_tags exp_conclusion_tags exp_capitals
)

# ── 执行 ────────────────────────────────────────────────────────────────

total=0
for t in "${TABLES[@]}"; do
  sql_fn="sql_$t"
  # heredoc 里带了结尾分号，套进 `(...) s` 前要先剥掉。
  query="$("$sql_fn")"
  query="${query%;}"
  n=$("${PSQL[@]}" -c "SELECT count(*) FROM ($query) s;")
  printf '  %-24s %s\n' "$t" "$n"
  total=$((total + ${n:-0}))
  if [ "$DRY" = "0" ]; then
    # 每条 INSERT 一行，喂给 sqlite3。整表一个事务：失败则该表不落任何行。
    { echo "BEGIN;"; "${PSQL[@]}" -c "$query"; echo "COMMIT;"; } \
      | sqlite3 -bail "$DB_PATH"
  fi
done

echo
if [ "$DRY" = "1" ]; then
  echo "（dry-run）共 $total 行，未写入。"
else
  echo "✅ 完成，共写入 $total 行 → $DB_PATH"
fi
