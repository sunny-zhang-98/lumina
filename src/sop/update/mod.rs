//! 场景写入侧拆成的独立入口：基础信息 / 工具 / 策略 / 资源 + 新建。
//!
//! 每个入口只改自己那几个字段，`entry` / `steps` 绝不动 —— 链只归 FlowBar
//! 的 `patch_step` / `apply_after` / `delete_step` / `link_to_scene` 管。
//!
//! 四个 `update_scene_*` 的骨架（写锁 → 读 sop → 读 scene → 改字段 → 落盘 → reload）
//! 都在 [`SopRegistry::edit_scene`] 里，各文件只负责「改哪几个字段」。

mod meta;
mod policies;
mod resources;
mod tools;

use super::spec::SceneSpec;
use super::{store, SopRegistry, StoreError};

impl SopRegistry {
    /// 在一个写锁里「读 scene → 交给 `apply` 改 → 写回 → reload」。
    ///
    /// 只改 `apply` 动的那几个字段，其余（尤其 `entry` / `steps`）原样保留。
    /// SOP 或 scene 不存在都返回 [`StoreError::NotFound`]。
    pub(super) fn edit_scene<F>(&self, sop_name: &str, scene_name: &str, apply: F) -> Result<(), StoreError>
    where
        F: FnOnce(&mut SceneSpec),
    {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let sop = self
            .get(sop_name)
            .ok_or_else(|| StoreError::NotFound(sop_name.to_string()))?;
        let mut spec = sop
            .scene(scene_name)
            .ok_or_else(|| StoreError::NotFound(format!("scene 不存在: {scene_name}")))?
            .spec
            .clone();

        apply(&mut spec);

        store::save_scene(&self.root, sop_name, &spec, None)?;
        self.reload();
        Ok(())
    }

    /// 新建场景：同名已存在则拒绝；链（`entry` / `steps`）由调用方给。
    pub fn create_scene(&self, sop_name: &str, spec: &SceneSpec) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let sop = self
            .get(sop_name)
            .ok_or_else(|| StoreError::NotFound(sop_name.to_string()))?;
        if sop.scene(&spec.name).is_some() {
            return Err(StoreError::Invalid(vec![format!(
                "场景 `{}` 已存在",
                spec.name
            )]));
        }

        store::save_scene(&self.root, sop_name, spec, None)?;
        self.reload();
        Ok(())
    }
}
