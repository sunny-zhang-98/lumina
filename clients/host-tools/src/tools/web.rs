//! `web.search` —— 网络搜索。
//!
//! **它至今仍是个占位实现**，这是从 hub 原样搬过来的状态（原来就返回
//! 「网络搜索暂未实现」）。搬过来的时候没有顺手实现它，因为那需要选一个搜索
//! 后端、配一个 API key，是另一个决定，不该混在「把工具搬到客户端」里做。
//!
//! 之所以还留着它（而不是删掉）：它已经在若干角色的 `roles.tools` 白名单里，
//! 删掉会让那些角色少一个工具。留一个诚实的占位，比留一个静默消失的名字好。

use super::{require_str, Env, LocalTool, ToolCtx, ToolError, ToolMeta};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct WebSearch;

#[async_trait]
impl LocalTool for WebSearch {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "web",
            name: "search",
            chinese_name: "网络搜索",
            group: "网络",
            description: "搜索互联网获取最新信息（暂未实现）",
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "搜索关键词" }
                },
                "required": ["query"]
            }),
        }
    }

    async fn invoke(&self, _env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let query = require_str(&input, "query")?;
        Ok(format!("网络搜索暂未实现。搜索关键词: {query}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::Staging;
    use std::time::Duration;

    #[tokio::test]
    async fn placeholder_still_echoes_the_query() {
        let d = std::env::temp_dir().join(format!("host-tools-web-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let env = Env {
            sandbox: Sandbox::new(&d).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        let out = WebSearch
            .invoke(&env, &ToolCtx::default(), json!({"query":"rust"}))
            .await
            .unwrap();
        assert!(out.contains("暂未实现") && out.contains("rust"), "{out}");
    }
}
