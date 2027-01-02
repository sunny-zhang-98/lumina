//! 场景策略引用（`policies`）。链不动。

use crate::sop::{SopRegistry, StoreError};

impl SopRegistry {
    /// 改场景引用的策略名列表。策略归属哪个工具由策略自身的 `tool` 字段决定。
    ///
    /// 其余字段原样保留，见 [`SopRegistry::edit_scene`]。
    pub fn update_scene_policies(
        &self,
        sop_name: &str,
        scene_name: &str,
        policies: Vec<String>,
    ) -> Result<(), StoreError> {
        self.edit_scene(sop_name, scene_name, |spec| {
            spec.policies = policies;
        })
    }
}
