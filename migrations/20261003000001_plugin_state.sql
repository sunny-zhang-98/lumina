-- 状态勾选所需的会话/角色列。
--
-- **实例不入库**。实例与「会话绑定了哪个实例」都是运行时事实，只活在内存里
-- （见 `plugins::binding`）。理由：实例的存在本身就等于「有一条活着的
-- WebSocket」，进程重启后这个事实自动消失，落库只会得到一份需要清理的幻觉。
-- 绑定同理 —— 绑定到一个已经消失的实例没有意义，重启后按下面的规则重新决定即可。
--
-- 这里只持久化**用户的选择**：
--   - `roles.state_selection` 是角色的默认勾选，形如 `["editor.cursor"]`
--   - `sessions.state_selection` 是会话级的覆盖。**NULL 表示「跟随角色默认」**，
--     这与空数组 `[]`（明确表示「这个会话一个状态都不要」）是两回事，
--     所以这一列可空、默认值不是 '[]'。
--
-- 勾选的 key 是**类型级**的完整名 `<plugin_id>.<state_key>`，与实例无关 ——
-- 和工具白名单同一套规则：换实例不改变勾选，也不改变生效结果。

ALTER TABLE sessions
    ADD COLUMN IF NOT EXISTS state_selection JSONB;

ALTER TABLE roles
    ADD COLUMN IF NOT EXISTS state_selection JSONB NOT NULL DEFAULT '[]'::jsonb;
