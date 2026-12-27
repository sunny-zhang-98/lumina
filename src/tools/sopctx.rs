//! 「这个工具写哪份 SOP」—— 组合工具（luamgr.*）的共同前提。
//!
//! SOP 是目录：`sop.yaml` 是岗位壳，工具住 `tools/<name>.yaml`。
//! 所以组合工具得先回答：**这次调用该写哪份 SOP？**
//!
//! 答案只能来自会话：`sessions.sop_name`。因此：
//!
//! - 纯对话会话（`sop_name` 为空）没有 SOP 可写，调用一律报错；
//! - 写入一律走 `SopRegistry::save_tool` / `remove_item`，复用它的写锁 / 校验 /
//!   内存索引同步。

use crate::sop::{SopRegistry, StoreError};
use uuid::Uuid;

/// 一次写入的目标。
#[derive(Clone)]
pub struct SopTarget {
    pub sops: SopRegistry,
    /// 会话绑定的 SOP 名。
    pub sop_name: String,
}

impl SopTarget {
    /// 从会话 id 定位到 SOP。会话没绑 SOP / SOP 已被删掉时返回明确错误。
    pub async fn resolve(
        sops: &SopRegistry,
        db: &sea_orm::DatabaseConnection,
        session_id: &str,
    ) -> Result<Self, String> {
        let Ok(sid) = Uuid::parse_str(session_id) else {
            return Err("工具调用缺少合法的会话 id，无法确定要改哪份 SOP。".into());
        };
        let name = crate::repositories::session::SessionRepository::sop_name(db, sid)
            .await
            .map_err(|e| format!("查询会话绑定失败: {e}"))?
            .filter(|n| !n.trim().is_empty())
            .ok_or_else(|| {
                "当前会话没有绑定 SOP（纯对话会话），组合工具只能写进某份 SOP 的 \
                 sop.yaml。请让用户在绑定了 SOP 的会话里调用。"
                    .to_string()
            })?;
        if sops.get(&name).is_none() {
            return Err(format!(
                "当前会话绑定的 SOP `{name}` 不在已加载列表里（文件可能已被删除），\
                 无法写入。请让用户先修复 SOP 文件。"
            ));
        }
        Ok(Self {
            sops: sops.clone(),
            sop_name: name,
        })
    }

    /// 读内存里的工具 → 改 → 写回 + 同步内存索引。
    pub fn save_tool(&self, spec: &crate::sop::ToolSpec) -> Result<(), String> {
        self.sops
            .save_tool(&self.sop_name, spec, None)
            .map_err(|e| match e {
                StoreError::Invalid(errs) => format!("改动没通过校验，未写入：{}", errs.join("；")),
                other => format!("写入 SOP `{}` 失败：{other}", self.sop_name),
            })
    }

    /// 删掉一个工具。
    pub fn remove_tool(&self, name: &str) -> Result<(), String> {
        self.sops
            .remove_item(&self.sop_name, "tools", name)
            .map_err(|e| match e {
                StoreError::NotFound(n) => format!("工具 `{n}` 不存在"),
                other => format!("删除工具失败：{other}"),
            })
    }

    /// 拿一份工具当前的定义（内存快照）。
    pub fn tool(&self, name: &str) -> Option<crate::sop::ToolSpec> {
        self.sops.get(&self.sop_name)?.tools.get(name).cloned()
    }

    /// 这份 SOP 全部工具名。
    pub fn tool_names(&self) -> Vec<String> {
        self.sops
            .get(&self.sop_name)
            .map(|s| s.tool_names())
            .unwrap_or_default()
    }
}
