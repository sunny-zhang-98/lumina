//! 「这个工具写哪份 SOP」—— 组合工具（luamgr.*）的共同前提。
//!
//! v2 里 SOP 是 scene 化目录：`sop.yaml` 是岗位壳，Lua 组合脚本住在
//! `SopSpec.scripts` 里。所以组合工具得先回答：**这次调用该写哪份 SOP？**
//!
//! 答案只能来自会话：`sessions.sop_name`。因此：
//!
//! - 纯对话会话（`sop_name` 为空）没有 SOP 可写，调用一律报错；
//! - 写入一律走 [`crate::sop::SopRegistry::save_sop`]，复用它的写锁 / 校验 /
//!   内存索引同步，不自己开一条写盘的路。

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

    /// 读内存 spec → 改 → 校验 → 写回 + 同步内存索引。
    ///
    /// `edit` 返回 `Err(错误列表)` 就整份不写盘。
    ///
    /// **不传 `expect_hash`**：工具是模型在跑的，它手里不可能有「用户视角的最新指纹」。
    /// 并发安全由 `SopRegistry::save_sop` 里那把写锁保证（同一份 SOP 的写请求串行）。
    pub fn edit<F>(&self, edit: F) -> Result<(), String>
    where
        F: FnOnce(&mut crate::sop::SopSpec) -> Result<(), Vec<String>>,
    {
        let sop = self
            .sops
            .get(&self.sop_name)
            .ok_or_else(|| format!("SOP `{}` 不在已加载列表里", self.sop_name))?;
        let mut spec = sop.spec.clone();
        edit(&mut spec)
            .map_err(|errs| format!("改动未通过，未写入：{}", errs.join("；")))?;
        self.sops
            .save_sop(&spec, None)
            .map_err(|e| match e {
                StoreError::Invalid(errs) => format!("改动没通过校验，未写入：{}", errs.join("；")),
                other => format!("写入 SOP `{}` 失败：{other}", self.sop_name),
            })
    }
}
