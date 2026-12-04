//! `tool.list`：列出当前能用的工具。
//!
//! 只给「名字 + 中文名 + 一句话说明」，完整参数 schema 走 `tool.detail`。
//! 分开是为了省上下文：几十个工具的 schema 全铺开，比把工具直接塞进 tools 数组
//! 还费 token，那就白折腾了。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "tool.list".into(),
        chinese_name: "查询工具列表".into(),
        group: "元.工具".into(),
        description: "列出当前可用的工具（名字 + 一句话说明）。\
列出的名字可以直接用于调用；要看某个工具的参数细节，用 tool.detail。"
            .into(),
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

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let kw = input
            .get("keyword")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();

        // 清单来自注册表，全量列出；下面再按白名单筛。
        //
        // 四个字段：内部名（带点，查模式表用）、API 名（下划线，给模型看）、
        // 中文名、说明。内部名不能从 API 名反推 —— `_` 换回 `.` 会拼错命名空间
        // （`gitlab.create_issue` → API 名里有两个 `_`）。
        let mut rows: Vec<(String, String, String, String)> = ctx
            .registry
            .all_names()
            .into_iter()
            .filter_map(|n| ctx.registry.get(&n))
            .map(|t| {
                let d = t.def();
                (
                    d.name.clone(),
                    crate::tools::to_api_name(&d.name),
                    d.chinese_name.clone(),
                    d.description.clone(),
                )
            })
            .collect();
        // 元工具本身不进清单：模型正在用它们，列出来没法让它「发现」什么新东西，
        // 反而诱导它去 `tool_invoke(name="tool_list")` 这种套娃调用。
        //
        // 这里比对的是 **API 名**（下划线）—— `list()` 给的就是这套写法，也就是
        // 模型会原样写进 `tool_use` 的那套。
        rows.retain(|(_, api, _, _)| {
            !matches!(
                api.as_str(),
                "tool_list" | "tool_detail" | "tool_invoke" | "tool_request" | "flow_get_mode"
            )
        });

        // 白名单过滤：只列当前授权表里的工具（角色 + 模式合并后的 effective）。
        // 授权表的 key 是**内部名**（带点），直接按内部名比。
        rows.retain(|(internal, _, _, _)| ctx.whitelist.contains_key(internal));

        if !kw.is_empty() {
            rows.retain(|(internal, api, cn, desc)| {
                internal.to_lowercase().contains(&kw)
                    || api.to_lowercase().contains(&kw)
                    || cn.to_lowercase().contains(&kw)
                    || desc.to_lowercase().contains(&kw)
            });
        }

        // 判空必须放在所有过滤之后，否则「白名单空」会漏成只剩表头的坏数据。
        if rows.is_empty() {
            return Ok(ToolOutcome::text(if kw.is_empty() {
                "当前没有可用工具。".to_string()
            } else {
                format!("没有匹配 `{kw}` 的工具。")
            }));
        }

        let esc = |s: &str| s.replace(',', "，").replace('\n', " ");
        // 加一列「模式」：模型分不清「这个工具能不能直接调、要不要等用户点」，
        // 于是要么白解释一通，要么以为免确认就把危险操作发出去。
        //
        // 值只有三种：`免确认` / `需确认` / 空（不在当前模式表里）。
        let mode_col = |internal: &str| -> &'static str {
            match ctx
                .mode()
                .as_ref()
                .and_then(|m| m.tool_auto_run.get(internal))
            {
                Some(true) => "免确认",
                Some(false) => "需确认",
                None => "",
            }
        };
        let mut out = String::from("name,chinese_name,mode,description\n");
        for (internal, api, cn, desc) in rows {
            // 说明取第一行：工具描述常常是几段，列表里铺开就没法看了
            let one_line = desc.lines().next().unwrap_or("").trim();
            out.push_str(&format!(
                "{},{},{},{}\n",
                esc(&api),
                esc(&cn),
                mode_col(&internal),
                esc(one_line),
            ));
        }

        // 结尾补一行当前模式 —— 单独一张表更好查，但一行更省 token，
        // 而模型的下一步动作只需要知道「我叫什么模式」。
        if let Some(m) = ctx.mode().as_ref() {
            let name = if m.name.trim().is_empty() {
                "（未命名）"
            } else {
                m.name.as_str()
            };
            out.push_str(&format!(
                "\n当前模式：{name}。要完整看清免确认 / 需确认 / 未授权，用 flow.get_mode。\n"
            ));
        }
        Ok(ToolOutcome::text(out))
    }
}
