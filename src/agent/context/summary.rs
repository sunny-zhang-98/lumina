//! 消息简写：把一条要 `summarize` 的消息压成一段纯规则摘要文本（不调模型）。

use crate::models::session::Message;
use crate::tools::ToolRegistry;
use serde_json::Value;

/// 助手文本首尾各留多少字，中间省略。
const ASSISTANT_EDGE: usize = 200;

/// 把一条消息压成摘要文本：用户意图、工具调用行、工具结果行、助手回复首尾。
pub(super) fn summarize_message(m: &Message, registry: &ToolRegistry) -> String {
    let mut intent = String::new();
    let mut calls: Vec<String> = Vec::new();
    let mut results: Vec<String> = Vec::new();
    let mut reply_parts: Vec<String> = Vec::new();

    for b in &m.content {
        match b["type"].as_str().unwrap_or("") {
            "text" => {
                if intent.is_empty() && m.role == "user" {
                    intent = b["text"].as_str().unwrap_or("").to_string();
                } else if m.role == "assistant" {
                    let t = b["text"].as_str().unwrap_or("");
                    if !t.trim().is_empty() {
                        reply_parts.push(t.to_string());
                    }
                }
            }
            // 纯图用户输入没文字时补占位，别把意图丢了。
            "image" => {
                if intent.is_empty() && m.role == "user" {
                    intent = "[图片]".to_string();
                }
            }
            "tool_use" => {
                let api = b["name"].as_str().unwrap_or("");
                calls.push(render_tool_call(registry, api, &b["input"]));
            }
            "tool_result" => results.push(render_tool_result(registry, b)),
            _ => {}
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if !intent.is_empty() {
        parts.push(format!("用户：{intent}"));
    }
    if !calls.is_empty() {
        parts.push(format!("调用：\n{}", calls.join("\n")));
    }
    if !results.is_empty() {
        parts.push(format!("结果：\n{}", results.join("\n")));
    }
    if !reply_parts.is_empty() {
        parts.push(format!("助手：{}", head_tail(&reply_parts.join("\n"))));
    }
    parts.join("\n")
}

/// 一条工具结果压成一行（单条简写拿不到 api 名，走 `result_label` 或回落纯文本）。
fn render_tool_result(registry: &ToolRegistry, block: &Value) -> String {
    let content = &block["content"];
    if let Some(tool) = registry.lookup_by_api_name("") {
        if let Some(template) = tool.def().tpl.result_label.as_deref() {
            if !template.trim().is_empty() {
                let mut ctx = tera::Context::new();
                ctx.insert("result", content);
                if let Ok(s) = tera::Tera::one_off(template, &ctx, false) {
                    let s = s.trim();
                    if !s.is_empty() {
                        return s.to_string();
                    }
                }
            }
        }
    }
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    };
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    if block["is_error"] == true {
        return format!("失败：{}", text.chars().take(30).collect::<String>());
    }
    text.chars().take(30).collect()
}

/// 一次工具调用压成一行：`fs.read_file: 读取 src/main.rs`（前缀是 API 名）。
fn render_tool_call(registry: &ToolRegistry, api_name: &str, input: &Value) -> String {
    let Some(tool) = registry.lookup_by_api_name(api_name) else {
        return api_name.to_string();
    };
    let template = tool.def().tpl.args_label.as_deref().unwrap_or("");
    if template.trim().is_empty() {
        return api_name.to_string();
    }
    match render_params_text(template, input) {
        Some(s) if !s.trim().is_empty() => format!("{api_name}: {}", s.trim()),
        _ => api_name.to_string(),
    }
}

/// 用 tera 渲染 `tpl.args_label`；模板写错就回落 None（只留工具名）。
fn render_params_text(template: &str, input: &Value) -> Option<String> {
    let mut ctx = tera::Context::new();
    if let Some(obj) = input.as_object() {
        for (k, v) in obj {
            ctx.insert(k, v);
        }
    }
    tera::Tera::one_off(template, &ctx, false).ok()
}

/// 取文本首尾各 `ASSISTANT_EDGE` 字，中间省略；不够长原样返回。
fn head_tail(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= ASSISTANT_EDGE * 2 {
        return text.to_string();
    }
    let head: String = chars[..ASSISTANT_EDGE].iter().collect();
    let tail: String = chars[chars.len() - ASSISTANT_EDGE..].iter().collect();
    format!("{head}…{tail}")
}
