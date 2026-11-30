# 贡献指南

感谢你愿意参与！本项目使用 [MIT License](LICENSE)，欢迎 Issue 与 Pull Request。

## 开发环境

- Rust（edition 2024）
- Node.js 20+ 与 pnpm

数据库固定为 SQLite，不需要单独安装，首次启动自动建库。

```bash
cargo run                                # 后端，自动 migration + seed
cd frontend && pnpm install && pnpm dev  # 前端 dev server
```

详细启动与配置见 [README.md](README.md)。

## 代码约定

- **数据库访问一律使用 SeaORM，禁止新增 sqlx 代码。** 历史遗留的 sqlx 只允许修改（顺手迁到 SeaORM），不允许按它的样子新增。详见 ARCHITECTURE「数据访问」一节。
- **绝对禁止删库重建。** `data/lumina.db` 里是真实数据，删掉不可恢复。改表结构一律写增量迁移：加列用 `ADD COLUMN`、改列名用 `RENAME COLUMN`；确实要重建表（SQLite 不支持的类型/约束变更）必须先 `PRAGMA foreign_keys=OFF` 且放在事务外，否则 `DROP TABLE` 会顺着 `ON DELETE CASCADE` 清空子表。细节见 ARCHITECTURE「数据安全」一节。
- 工具内部名用 `.` 分隔（如 `fs.read_file`），转 API 名时点变下划线。
- 新增工具的实现方式见 README「添加工具」。

## 提交前自检

```bash
cargo build            # 后端编译通过
cd frontend && pnpm type-check && pnpm test
```

## 提交 PR

1. Fork 并从 `main` 切出分支。
2. 保持改动聚焦，一次 PR 做一件事。
3. 写清楚动机与改动点；涉及行为变化请同步更新文档。
4. 确认 CI 通过后提交。

> 注意：不要在提交里包含 `.env`、密钥、个人绝对路径或构建产物。
