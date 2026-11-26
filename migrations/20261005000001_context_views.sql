-- 消息选择器：上下文视图。
--
-- 一个会话可以有多份视图，每份视图记录「哪些轮被怎么处理」。
-- 轮的定义见 src/agent/mod.rs 的 split_turns：锚点是一条用户输入消息的 id。

CREATE TABLE IF NOT EXISTS context_views (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    name VARCHAR(255) NOT NULL DEFAULT '视图',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_context_views_session ON context_views(session_id);

-- 视图里的每条处理规则：某一轮 -> 一个动作（互斥）。
-- keep 不落库；exclude 无 payload；compress / summarize 把结果塞 payload。
CREATE TABLE IF NOT EXISTS context_view_items (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    view_id UUID NOT NULL REFERENCES context_views(id) ON DELETE CASCADE,
    turn_anchor_id UUID NOT NULL,
    action VARCHAR(20) NOT NULL CHECK (action IN ('exclude', 'compress', 'summarize')),
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (view_id, turn_anchor_id)
);

CREATE INDEX IF NOT EXISTS idx_context_view_items_view ON context_view_items(view_id);

-- 会话当前激活的视图。NULL = 无激活视图（全部 keep）。
ALTER TABLE sessions
    ADD COLUMN IF NOT EXISTS active_view_id UUID REFERENCES context_views(id) ON DELETE SET NULL;
