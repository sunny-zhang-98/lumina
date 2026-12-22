# Changelog

本项目的所有重要变更记录于此。格式参考 [Keep a Changelog](https://keepachangelog.com/)，版本号遵循 [SemVer](https://semver.org/)。

## [Unreleased]

## [0.1.2] - 2026-01-09

### Added
- 错误分类：`error` 事件带上 `code`（api_key / rate_limit / model_config / network / stream / unknown），前端据此给出对应引导

### Changed
- 聊天页头部：去掉会话 id 徽章；会话 / 角色配置 / 插件 改为无边框文字链接并排在标题后
- 分支切换按钮改为同风格的无边框文字样式
- 上下文 token 与累计消耗合并为一个读数组件，前置「总消耗」「上下文」文字

### Fixed
- 行内代码（markdown `code`）与工具名的底色误用了弹窗遮罩色 `--ds-overlay-soft`，导致显示成深灰块

## [0.1.1] - 2026-12-19

### Added
- 视觉能力：支持图片输入（vision），新增 `fs.read_image` 工具，模型可直接读取本地图片
- 插件协议初版：外部插件通过 WebSocket 主动注册，配套 JS SDK `@lumina-harness/plugin`
- 流程：指令节点支持 `attach_input`，执行前可先让用户补一句话
- 工作区：选目录支持「最近使用」，建会话时即可定工作目录
- 上下文：消息目录改为悬浮折叠面板；会话列表改为 `s` 键打开的弹窗
- 策略支持快速保存
- 讲解视频工程（Remotion）与音效

### Changed
- 消息简写逻辑重做，统一上下文轮号到后端轮表
- 工具调用逻辑重构，修复工具结果乱序导致的 API 400
- 移除消息压缩功能
- 界面与图标统一到 Element Plus，主题色与视频色板对齐；弹窗统一改用 `ElDialog`
- 打开会话的默认端口改为 2663
- 移除插件状态功能

### Fixed
- 模型设置页丢失 vision 字段
- 无视觉模型也能打开发过图片的会话
- 提示音只在本标签页当前会话响
- 插件审批关闭 tab 与 run 冲突
- 消息时间显示、流式恢复吸底、刷新后审批卡片不翻面
- 首次开源发布准备：MIT 许可证、贡献指南、CHANGELOG
- CI：三平台构建，推送 `v*` tag 自动发 GitHub Release 与 npm 包

[Unreleased]: https://github.com/sunny-zhang-98/lumina/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/sunny-zhang-98/lumina/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/sunny-zhang-98/lumina/compare/0.1.0...v0.1.1
