//! 场景基础信息：标题 / 提示词 / 继承 / 仅继承。链不动。

use crate::sop::spec::PromptSpec;
use crate::sop::{SopRegistry, StoreError};

impl SopRegistry {
    /// 改基础信息：`title` / `persona` / `extends` / `inherit_only`。
    ///
    /// 其余字段（`steps` / `entry` / `tools` / `policies` / `resources` / `remove`）
    /// 原样保留，见 [`SopRegistry::edit_scene`]。
    #[allow(clippy::too_many_arguments)]
    pub fn update_scene_meta(
        &self,
        sop_name: &str,
        scene_name: &str,
        title: Option<String>,
        persona: Option<PromptSpec>,
        extends: Vec<String>,
        inherit_only: bool,
    ) -> Result<(), StoreError> {
        self.edit_scene(sop_name, scene_name, |spec| {
            spec.title = title;
            spec.persona = persona;
            spec.extends = extends;
            spec.inherit_only = inherit_only;
        })
    }
}
