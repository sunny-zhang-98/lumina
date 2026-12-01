//! `tool.list`：列出当前能用的工具。
//!
//! 只给「名字 + 中文名 + 一句话说明」，完整参数 schema 走 `tool.detail`。
//! 分开是为了省上下文：几十个工具的 schema 全铺开，比把工具直接塞进 tools 数组
//! 还费 token，那就白折腾了。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolRunner};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "tool.list".into(),
        chinese_name: "查询工具列表".into(),
        group: "元.工具".into(),
        description: "列出当前可用的工具（名字 + 一句话说明）。\
要看某个工具的参数细节，用 tool.detail；要执行，用 tool.invoke。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "keyword": {
                    "type": "string",
                    "description": "可选，按名字或说明过滤（子串匹配，不区分大小写）"
                }
            }
        }),
        params_html: String::new(),
        params_text: String::new(),
        result_html: String::new(),
    }
}

pub struct ToolList;

#[async_trait]
impl Tool for ToolList {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    /// 裸执行没有工具清单可用 —— 清单来自注册表，而注册表不在工具自己手里。
    /// 正常路径永远走 `execute_with`。这里给一句明确的错误，好过返回空列表
    /// 让模型以为「一个工具都没有」。
    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("tool.list 需要执行者上下文，请通过 agent loop 调用".into())
    }

    async fn execute_with(
        &self,
        input: Value,
        _ctx: &ToolContext,
        runner: &(dyn ToolRunner),
    ) -> Result<ToolOutcome, String> {
        let kw = input
            .get("keyword")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();

        let mut rows = runner.list().await;
        // 元工具本身不进清单：模型正在用它们，列出来没法让它「发现」什么新东西，
        // 反而诱导它去 `tool.invoke(name="tool.list")` 这种套娃调用。
        rows.retain(|(name, _, _)| !matches!(
            name.as_str(),
            "tool.list" | "tool.detail" | "tool.invoke" | "tool.request"
        ));
        if !kw.is_empty() {
            rows.retain(|(name, cn, desc)| {
                name.to_lowercase().contains(&kw)
                    || cn.to_lowercase().contains(&kw)
                    || desc.to_lowercase().contains(&kw)
            });
        }
        if rows.is_empty() {
            return Ok(ToolOutcome::text(if kw.is_empty() {
                "当前没有可用工具。".to_string()
            } else {
                format!("没有匹配 `{kw}` 的工具。")
            }));
        }

        let wl = runner.whitelist();
        let esc = |s: &str| s.replace(',', "，").replace('\n', " ");
        let mut out = String::from("name,chinese_name,description\n");
        for (name, cn, desc) in rows {
            // 说明取第一行：工具描述常常是几段，列表里铺开就没法看了
            let one_line = desc.lines().next().unwrap_or("").trim();
            let in_wl = wl.contains_key(&name);
            if ! in_wl {
                continue
            }
            out.push_str(&format!(
                "{},{},{}\n",
                esc(&name),
                esc(&cn),
                esc(one_line),
            ));
        }
        Ok(ToolOutcome::text(out))
    }
}
