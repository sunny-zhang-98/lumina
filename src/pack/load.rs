//! 包文件的加载：只读 yaml、不展开继承。

use super::spec::{PolicyPackSpec, ToolPackSpec};
use std::path::Path;

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Yaml(serde_yaml::Error),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "读取失败: {e}"),
            LoadError::Yaml(e) => write!(f, "解析失败: {e}"),
        }
    }
}

pub fn load_tool_pack(path: &Path) -> Result<ToolPackSpec, LoadError> {
    let text = std::fs::read_to_string(path).map_err(LoadError::Io)?;
    serde_yaml::from_str(&text).map_err(LoadError::Yaml)
}

pub fn load_policy_pack(path: &Path) -> Result<PolicyPackSpec, LoadError> {
    let text = std::fs::read_to_string(path).map_err(LoadError::Io)?;
    serde_yaml::from_str(&text).map_err(LoadError::Yaml)
}
