-- 为 roles 表添加 default_model_id
ALTER TABLE roles ADD COLUMN IF NOT EXISTS default_model_id TEXT;

-- 为 messages 表添加 model_id（记录本条消息用的模型）
ALTER TABLE messages ADD COLUMN IF NOT EXISTS model_id TEXT;
