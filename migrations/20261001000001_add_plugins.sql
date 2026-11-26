-- 外部插件注册表
-- 插件通过 POST /api/plugins/register 主动报备自己，这里持久化其清单，
-- 以便后端重启后无需回连插件即可重建工具注册表。
CREATE TABLE IF NOT EXISTS plugins (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    plugin_id VARCHAR(64) NOT NULL UNIQUE,
    label VARCHAR(255) NOT NULL DEFAULT '',
    version VARCHAR(64) NOT NULL DEFAULT '',
    protocol_version VARCHAR(16) NOT NULL,
    base_url TEXT NOT NULL,
    token TEXT,
    -- 完整注册请求（含工具清单），重启时据此重建工具
    manifest JSONB NOT NULL DEFAULT '{}'::jsonb,
    status VARCHAR(32) NOT NULL DEFAULT 'unknown',
    last_error TEXT,
    registered_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_plugins_plugin_id ON plugins(plugin_id);
