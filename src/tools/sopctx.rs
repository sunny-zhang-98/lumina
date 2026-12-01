//! 「这个工具写哪份 SOP」—— 策略工具 / 组合工具的共同前提。
//!
//! 角色被 SOP 取代之后，工具白名单、放行策略、Lua 组合脚本**全部住在
//! `~/.lumina/sops/<name>/sop.yaml` 里**，不再有全局的 DB 表。所以这两族
//! 工具都得先回答一个问题：**这次调用该写哪份 SOP？**
//!
//! 答案只能来自会话：`sessions.sop_name`。因此：
//!
//! - 纯对话会话（`sop_name` 为空）没有 SOP 可写，调用一律报错；
//! - 写入一律走 [`crate::sop::SopRegistry::update`]，复用它的写锁 / 指纹比对 /
//!   校验 / 内存索引同步，不自己开一条写盘的路。
//!
//! 定位键也跟着变了：yaml 里策略的身份是 **key（名字）**，不是 DB 的 uuid；
//! 组合脚本的身份同样是 `scripts` 的 key。这里的 `resolve` 只负责前一半。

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
                "当前会话没有绑定 SOP（纯对话会话），策略 / 组合工具只能写进某份 SOP 的 \
                 sop.yaml。请让用户在绑定了 SOP 的会话里调用。"
                    .to_string()
            })?;
        if sops.get(&name).is_none() {
            return Err(format!(
                "当前会话绑定的 SOP `{name}` 不在已加载列表里（文件可能已被删除），\
                 无法写入。请让用户先修复 SOP 文件。"
            ));
        }
        Ok(Self { sops: sops.clone(), sop_name: name })
    }

    /// 读盘 → 改 → 校验 → 写回 + 同步内存索引。
    ///
    /// `edit` 返回 `Err(错误列表)` 就整份不写盘。
    ///
    /// **不传 `expect_hash`**：工具是模型在跑的，它手里不可能有「用户视角的最新指纹」，
    /// 传一个猜的值只会随机撞 `Stale`。并发安全由 `SopRegistry::update` 里那把它
    /// 自己的写锁保证（同一份 SOP 的写请求串行）。
    pub fn edit<F>(&self, edit: F) -> Result<(), String>
    where
        F: FnOnce(&mut crate::sop::SopSpec) -> Result<(), Vec<String>>,
    {
        self.sops
            .update(&self.sop_name, None, edit)
            .map_err(|e| match e {
                StoreError::Invalid(errs) => format!("改动没通过校验，未写入：{}", errs.join("；")),
                other => format!("写入 SOP `{}` 失败：{other}", self.sop_name),
            })
    }
}

/// 策略 key 校验：它是 `modes` 引用策略时写的名字，不能为空、不能含换行。
pub fn check_policy_key(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("策略 key 不能为空（它就是 `modes` 引用它时用的名字）".into());
    }
    if key.contains('\n') || key.contains('\r') {
        return Err("策略 key 不能含换行".into());
    }
    Ok(())
}

/// kind 合法性。三族工具共用这一份。
pub const KINDS: [&str; 3] = ["blacklist", "whitelist", "danger"];

pub fn kind_ok(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// `expect` 按 kind 校验：danger 认 safe/risky，其余认 pass/ask/deny。
pub fn valid_expect(kind: &str, v: &str) -> bool {
    match kind {
        "danger" => v == "safe" || v == "risky",
        _ => matches!(v, "pass" | "ask" | "deny"),
    }
}

/// 校验组合脚本在 `scripts` 里用的 key。
///
/// 组合脚本最终以 `lua.<key>` 注册成工具，所以 key 必须满足工具名的局部名约束。
pub fn check_script_key(key: &str) -> Result<(), String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("组合工具名不能为空".into());
    }
    if k.contains('.') {
        return Err(format!("`{k}` 不应带命名空间，只填 `lua.` 后面那部分"));
    }
    if !crate::tools::is_valid_local_name(k) {
        return Err(format!("`{k}` 非法：只能含字母、数字、下划线、连字符"));
    }
    Ok(())
}
