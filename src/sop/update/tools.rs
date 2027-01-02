//! 场景工具授权（`tools` + `remove`）。链不动。

use crate::sop::spec::ToolGrant;
use crate::sop::{SopRegistry, StoreError};
use indexmap::IndexMap;

impl SopRegistry {
    /// 改工具授权：`tools`（工具名 → `auto_run`）与 `remove`（从继承结果删掉的名字）。
    ///
    /// 其余字段原样保留，见 [`SopRegistry::edit_scene`]。
    pub fn update_scene_tools(
        &self,
        sop_name: &str,
        scene_name: &str,
        tools: IndexMap<String, ToolGrant>,
        remove: Vec<String>,
    ) -> Result<(), StoreError> {
        self.edit_scene(sop_name, scene_name, |spec| {
            spec.tools = tools;
            spec.remove = remove;
        })
    }
}
