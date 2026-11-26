-- 插件表 v2：从「重建工具的依据」降级为「曾经接入过」的缓存。
--
-- v1 里这张表是系统恢复工具注册表的来源（base_url + manifest），
-- 重启时按它重建工具、不回连插件。v2 里工具来自**活着的 WebSocket 连接**，因此：
--
--   * base_url             —— 不再有系统回调，失去意义
--   * token                —— 握手时校验一次就够，没有第二个 token 要存
--   * status / last_error  —— 被「在线/离线」取代。那是运行时事实（连接在不在），
--                             不进 DB。离线在 v2 里不是错误状态，只是断开了。
--   * label                —— 显示名现在是**实例**的属性（一个插件类型可以有多个
--                             实例，如两个编辑器标签页），类型级别上放一个名字没有意义
--   * protocol_version     —— 保留：记录最后一次是按哪个协议版本接入的，排查老插件有用
--   * manifest             —— 保留，但语义变为「上次见到时的工具/状态清单」，
--                             **不再用于重建任何东西**，只供离线插件在面板上展示
--   * last_seen_at         —— 新增。用于区分「刚断开的」和「很久没来过的」

ALTER TABLE plugins DROP COLUMN IF EXISTS base_url;
ALTER TABLE plugins DROP COLUMN IF EXISTS token;
ALTER TABLE plugins DROP COLUMN IF EXISTS status;
ALTER TABLE plugins DROP COLUMN IF EXISTS last_error;
ALTER TABLE plugins DROP COLUMN IF EXISTS label;
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS last_seen_at TIMESTAMPTZ;
