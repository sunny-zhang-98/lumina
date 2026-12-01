//! `sessions.workspace_root`：会话的工作目录。
//!
//! # 为什么落库
//!
//! 它原本只存在 `SessionLive`（内存）里，重启就没了。而它决定的是
//! **本机工具能不能用** —— 用户设好目录、关掉应用、第二天打开发现
//! 所有文件工具都报 `NO_WORKSPACE`，那是不能接受的。
//!
//! # 为什么存原样字符串而不是 canonicalize 后的路径
//!
//! 用户可能填一个符号链接目录，或者先填了路径、目录稍后才建出来。
//! 在设置的那一刻就把路径定死成 canonical 形式，这两件事都会坏掉。
//! 沙箱每次调用时自己 canonicalize（见 `tools::shell::sandbox_of`）。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(Iden)]
enum Sessions {
    Table,
    WorkspaceRoot,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Sessions::Table)
                    .add_column(ColumnDef::new(Sessions::WorkspaceRoot).text().null())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Sessions::Table)
                    .drop_column(Sessions::WorkspaceRoot)
                    .to_owned(),
            )
            .await
    }
}
