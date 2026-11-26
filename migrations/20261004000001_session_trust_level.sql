-- 会话级信任度档位（1..=5），决定每轮思考 + 回答可用的 token 总量。
--
-- NULL = 跟随默认档。与 state_selection 的 NULL 语义一致：
-- NULL 不是「第 1 档」，而是「用户没表过态」。
ALTER TABLE sessions
    ADD COLUMN IF NOT EXISTS trust_level SMALLINT
        CHECK (trust_level IS NULL OR trust_level BETWEEN 1 AND 5);
