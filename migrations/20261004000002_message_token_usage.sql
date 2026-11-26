-- 每条 assistant 消息对应的**那一次** LLM 调用的 token 用量。
--
-- 为什么挂在 messages 上而不是给 sessions 记一个累计计数器：
-- 用量本来就是「调用」的属性，一个 agent loop 轮次里可能有多次 LLM 调用
-- （每次工具往返一次），累计值该由 SUM 推出来，而不是另外维护一份会漂移的副本。
-- 会话级累计 = `SELECT SUM(...) FROM messages WHERE session_id = $1`。
--
-- 四个字段的口径已对着真实接口实测过（DeepSeek 的 Anthropic 兼容层）：
-- `input_tokens` **不含**缓存命中，二者互斥 —— 一次 250 token 的 prompt，
-- 首轮报 input=250/cache_read=0，命中缓存后报 input=122/cache_read=128。
-- 所以总消耗 = 四者之和，不需要 de-overlap。
-- `cache_creation_input_tokens` 该 provider 恒为 0（它没有显式 cache-write 概念），
-- 但列照留 —— 换个 provider（真 Anthropic）就会用上。
--
-- 只有 assistant 消息有意义，user / tool_result 行保持 0。
-- provider 不报 usage 时也是 0 —— 0 的意思是「没拿到」，不是「没消耗」。
ALTER TABLE messages
    ADD COLUMN IF NOT EXISTS input_tokens BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS output_tokens BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS cache_read_input_tokens BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS cache_creation_input_tokens BIGINT NOT NULL DEFAULT 0;
