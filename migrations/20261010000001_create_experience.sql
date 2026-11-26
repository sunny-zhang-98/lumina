-- 经验系统：行动 / 结论 / 标签 + 带权关联
-- 主键沿用经验系统原本的自增 int（不跟 roles/sessions 的 UUID）。
-- 理由：这些 id 会作为工具参数直接暴露给 LLM，让模型在 tool_use 里
-- 填写整数比填 UUID 更省 token、也更不容易抄错；关联表的两列因此都是 int。

CREATE TABLE IF NOT EXISTS exp_actions (
    id          SERIAL PRIMARY KEY,
    title       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL DEFAULT 'planned',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS exp_conclusions (
    id          SERIAL PRIMARY KEY,
    title       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL DEFAULT 'unverified',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS exp_tags (
    id   SERIAL PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);

-- 标签关联（纯连接表，无权重）
CREATE TABLE IF NOT EXISTS exp_action_tags (
    action_id INTEGER NOT NULL REFERENCES exp_actions(id) ON DELETE CASCADE,
    tag_id    INTEGER NOT NULL REFERENCES exp_tags(id) ON DELETE CASCADE,
    PRIMARY KEY (action_id, tag_id)
);

CREATE TABLE IF NOT EXISTS exp_conclusion_tags (
    conclusion_id INTEGER NOT NULL REFERENCES exp_conclusions(id) ON DELETE CASCADE,
    tag_id        INTEGER NOT NULL REFERENCES exp_tags(id) ON DELETE CASCADE,
    PRIMARY KEY (conclusion_id, tag_id)
);

-- 带权关联：这三张是系统「学习」的载体，weight 被夹在 [0.1, 10.0]
CREATE TABLE IF NOT EXISTS exp_action_conclusion_links (
    action_id     INTEGER NOT NULL REFERENCES exp_actions(id) ON DELETE CASCADE,
    conclusion_id INTEGER NOT NULL REFERENCES exp_conclusions(id) ON DELETE CASCADE,
    weight        REAL NOT NULL DEFAULT 1.0,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (action_id, conclusion_id)
);

-- 行动↔行动：存前把两端 id 排序，小的当 from，保证 A-B 与 B-A 是同一条
CREATE TABLE IF NOT EXISTS exp_action_links (
    action_id_from INTEGER NOT NULL REFERENCES exp_actions(id) ON DELETE CASCADE,
    action_id_to   INTEGER NOT NULL REFERENCES exp_actions(id) ON DELETE CASCADE,
    weight         REAL NOT NULL DEFAULT 1.0,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (action_id_from, action_id_to),
    CHECK (action_id_from < action_id_to)
);

CREATE TABLE IF NOT EXISTS exp_conclusion_links (
    conclusion_id_from INTEGER NOT NULL REFERENCES exp_conclusions(id) ON DELETE CASCADE,
    conclusion_id_to   INTEGER NOT NULL REFERENCES exp_conclusions(id) ON DELETE CASCADE,
    weight             REAL NOT NULL DEFAULT 1.0,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (conclusion_id_from, conclusion_id_to),
    CHECK (conclusion_id_from < conclusion_id_to)
);

-- 搜索会话：记录一次 recommend 和用户对每条「结论×来源行动」的勾选，供学习
CREATE TABLE IF NOT EXISTS exp_sessions (
    id         SERIAL PRIMARY KEY,
    keyword    TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS exp_selections (
    session_id    INTEGER NOT NULL REFERENCES exp_sessions(id) ON DELETE CASCADE,
    conclusion_id INTEGER NOT NULL REFERENCES exp_conclusions(id) ON DELETE CASCADE,
    action_id     INTEGER NOT NULL REFERENCES exp_actions(id) ON DELETE CASCADE,
    selected      BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (session_id, conclusion_id, action_id)
);

-- 检索热点：按状态/标签筛选、按标题判重都会用到
CREATE INDEX IF NOT EXISTS idx_exp_actions_status ON exp_actions(status);
CREATE INDEX IF NOT EXISTS idx_exp_conclusions_status ON exp_conclusions(status);
CREATE INDEX IF NOT EXISTS idx_exp_action_links_from ON exp_action_links(action_id_from);
