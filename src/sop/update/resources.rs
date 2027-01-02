//! 场景资源规则（`resources` + `resource_default`）。链不动。

use crate::sop::spec::{ResourceMode, ResourceRule};
use crate::sop::{SopRegistry, StoreError};

impl SopRegistry {
    /// 改资源规则与默认档位。链不动。
    ///
    /// 其余字段原样保留，见 [`SopRegistry::edit_scene`]。
    pub fn update_scene_resources(
        &self,
        sop_name: &str,
        scene_name: &str,
        resources: Vec<ResourceRule>,
        resource_default: Option<ResourceMode>,
    ) -> Result<(), StoreError> {
        self.edit_scene(sop_name, scene_name, |spec| {
            spec.resources = resources;
            spec.resource_default = resource_default;
        })
    }
}
