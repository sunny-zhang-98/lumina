-- 行动增加三个 1-5 的等级：紧急度 / 重要度 / 难度
-- 默认 3（中间值），并加 CHECK 约束把取值夹在 [1,5]。

ALTER TABLE exp_actions
    ADD COLUMN IF NOT EXISTS urgency    SMALLINT NOT NULL DEFAULT 3,
    ADD COLUMN IF NOT EXISTS importance SMALLINT NOT NULL DEFAULT 3,
    ADD COLUMN IF NOT EXISTS difficulty SMALLINT NOT NULL DEFAULT 3;

ALTER TABLE exp_actions
    ADD CONSTRAINT exp_actions_urgency_range    CHECK (urgency    BETWEEN 1 AND 5),
    ADD CONSTRAINT exp_actions_importance_range CHECK (importance BETWEEN 1 AND 5),
    ADD CONSTRAINT exp_actions_difficulty_range CHECK (difficulty BETWEEN 1 AND 5);
