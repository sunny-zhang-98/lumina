//! Tavily 系列工具：search / extract / crawl / map。
//!
//! key 从环境变量 `TAVILY_API_KEY` 读（不设则该工具调用时报错，不影响注册）。
//! 四个接口各是一个独立工具，参数 schema 保持窄而清晰，方便 LLM 挑对。

use crate::tools::{Tool, ToolDef, ToolTpl};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::LazyLock;

const BASE: &str = "https://api.tavily.com";
const MAX_RESULTS: u64 = 5;

/// 发一个 POST 到 Tavily，非 2xx 时返回错误文本，成功则返回解析后的 JSON。
async fn post_json(path: &str, body: Value) -> Result<Value, String> {
    let key = std::env::var("TAVILY_API_KEY")
        .map_err(|_| "未配置 TAVILY_API_KEY 环境变量，无法使用 Tavily".to_string())?;
    let resp = reqwest::Client::new()
        .post(format!("{BASE}{path}"))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求 Tavily {path} 失败：{e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取响应失败：{e}"))?;
    if !status.is_success() {
        return Err(format!(
            "Tavily 返回 {status}：{}",
            text.chars().take(300).collect::<String>()
        ));
    }
    serde_json::from_str(&text).map_err(|e| format!("解析响应失败：{e}"))
}

/// 取字符串参数（去空白），空则视为未提供。
fn str_arg(input: &Value, key: &str) -> Option<String> {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 取字符串数组参数，过滤空项。
fn str_list(input: &Value, key: &str) -> Vec<String> {
    input
        .get(key)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

// ── web.tavily_search ────────────────────────────────────────────────────

fn search_def() -> ToolDef {
    ToolDef {
        name: "web.tavily_search".into(),
        chinese_name: "联网搜索(Tavily)".into(),
        group: "网络.搜索".into(),
        description: "用 Tavily 搜索互联网，返回若干条结果（标题、URL、内容摘要）。\
适合需要最新信息、事实核查、找资料的时候。".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "搜索关键词或问题" },
                "max_results": { "type": "integer", "description": "返回条数，默认 5，最多 10" }
            },
            "required": ["query"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">搜索</span><span>{{ query }}</span></div>"#
                    .into(),
            ),
            args_label: Some("搜索 {{ query }}".into()),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct TavilySearch;

#[async_trait]
impl Tool for TavilySearch {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(search_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let query = str_arg(&input, "query").ok_or("缺少 query 参数")?;
        let n = input
            .get("max_results")
            .and_then(|v| v.as_u64())
            .unwrap_or(MAX_RESULTS)
            .clamp(1, 10);

        let v = post_json(
            "/search",
            json!({ "query": query, "max_results": n, "include_raw_content": false }),
        )
        .await?;

        let Some(results) = v
            .get("results")
            .and_then(|r| r.as_array())
            .filter(|r| !r.is_empty())
        else {
            return Ok(format!("没有找到「{query}」的结果。"));
        };

        let mut out = format!("「{query}」的搜索结果（{} 条）：\n", results.len());
        for (i, r) in results.iter().enumerate() {
            let title = r
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or("(无标题)");
            let url = r.get("url").and_then(|x| x.as_str()).unwrap_or("");
            let content = r.get("content").and_then(|x| x.as_str()).unwrap_or("");
            out.push_str(&format!("\n{}. {title}\n   {url}\n   {content}\n", i + 1));
        }
        Ok(out)
    }
}

// ── web.tavily_extract ───────────────────────────────────────────────────

fn extract_def() -> ToolDef {
    ToolDef {
        name: "web.tavily_extract".into(),
        chinese_name: "抓取网页正文(Tavily)".into(),
        group: "网络.抓取".into(),
        description: "给定一个或多个 URL，用 Tavily 抓取它们的正文内容。\
适合已知网址、想读全文的场景。抓不到的 URL 会在结果里标出失败原因。".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "urls": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "要抓取的 URL 列表，最多 20 个"
                },
                "query": { "type": "string", "description": "可选：用户意图，用于按相关性重排正文片段" },
                "extract_depth": {
                    "type": "string",
                    "enum": ["basic", "advanced"],
                    "description": "抓取深度，默认 basic；advanced 更贵但能处理 JS 重的页面"
                }
            },
            "required": ["urls"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">抓取</span><span>{{ urls }}</span></div>"#
                    .into(),
            ),
            args_label: Some("抓取 {{ urls }}".into()),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct TavilyExtract;

#[async_trait]
impl Tool for TavilyExtract {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(extract_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let urls = str_list(&input, "urls");
        if urls.is_empty() {
            return Err("缺少 urls 参数（至少一个 URL）".into());
        }

        let mut body = json!({
            "urls": urls,
            "extract_depth": str_arg(&input, "extract_depth").unwrap_or_else(|| "basic".into()),
        });
        if let Some(q) = str_arg(&input, "query") {
            body["query"] = json!(q);
        }

        let v = post_json("/extract", body).await?;

        let mut out = String::new();
        if let Some(rows) = v.get("results").and_then(|r| r.as_array()) {
            for r in rows {
                let url = r
                    .get("url")
                    .and_then(|x| x.as_str())
                    .unwrap_or("(未知 URL)");
                let content = r.get("raw_content").and_then(|x| x.as_str()).unwrap_or("");
                out.push_str(&format!("\n### {url}\n{content}\n"));
            }
        }
        if let Some(rows) = v.get("failed_results").and_then(|r| r.as_array()) {
            for r in rows {
                let url = r
                    .get("url")
                    .and_then(|x| x.as_str())
                    .unwrap_or("(未知 URL)");
                let err = r
                    .get("error")
                    .and_then(|x| x.as_str())
                    .unwrap_or("未知错误");
                out.push_str(&format!("\n### 抓取失败 {url}\n原因：{err}\n"));
            }
        }
        if out.is_empty() {
            return Ok("没有抓到任何内容。".into());
        }
        Ok(format!("抓取结果：\n{out}"))
    }
}

// ── web.tavily_crawl ─────────────────────────────────────────────────────

fn crawl_def() -> ToolDef {
    ToolDef {
        name: "web.tavily_crawl".into(),
        chinese_name: "爬取站点(Tavily)".into(),
        group: "网络.抓取".into(),
        description: "从起始 URL 出发爬取一个站点的多页内容，可限制深度、广度、总页数，\
也支持只爬/排除某些路径。适合要成批读某个站点（如文档、博客）时使用。\
它会真的抓正文，比 map 更重，注意页数上限。".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "起始站点 URL" },
                "instructions": { "type": "string", "description": "可选：自然语言指令，说明想找什么内容" },
                "max_depth": { "type": "integer", "description": "爬取深度 1-5，默认 1" },
                "max_breadth": { "type": "integer", "description": "每层最多跟随多少链接，默认 20" },
                "limit": { "type": "integer", "description": "总处理页数上限，默认 50" },
                "select_paths": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "可选：只爬匹配这些正则的路径，如 /docs/.*"
                },
                "exclude_paths": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "可选：跳过匹配这些正则的路径"
                }
            },
            "required": ["url"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">爬取</span><span>{{ url }}</span></div>"#
                    .into(),
            ),
            args_label: Some("爬取 {{ url }}".into()),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct TavilyCrawl;

#[async_trait]
impl Tool for TavilyCrawl {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(crawl_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let url = str_arg(&input, "url").ok_or("缺少 url 参数")?;

        let mut body = json!({ "url": url });
        if let Some(v) = str_arg(&input, "instructions") {
            body["instructions"] = json!(v);
        }
        if let Some(v) = input.get("max_depth").and_then(|x| x.as_u64()) {
            body["max_depth"] = json!(v.clamp(1, 5));
        }
        if let Some(v) = input.get("max_breadth").and_then(|x| x.as_u64()) {
            body["max_breadth"] = json!(v.clamp(1, 500));
        }
        if let Some(v) = input.get("limit").and_then(|x| x.as_u64()) {
            body["limit"] = json!(v.max(1));
        }
        for key in ["select_paths", "exclude_paths"] {
            let list = str_list(&input, key);
            if !list.is_empty() {
                body[key] = json!(list);
            }
        }

        let v = post_json("/crawl", body).await?;
        fmt_pages(&v, "爬取", &url)
    }
}

// ── web.tavily_map ───────────────────────────────────────────────────────

fn map_def() -> ToolDef {
    ToolDef {
        name: "web.tavily_map".into(),
        chinese_name: "站点地图(Tavily)".into(),
        group: "网络.抓取".into(),
        description: "从起始 URL 出发梳理一个站点的链接结构（不抓正文），返回一份 URL 清单。\
适合先摸清站点有哪些页面、再决定抓哪些。比 crawl 轻得多。".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "起始站点 URL" },
                "instructions": { "type": "string", "description": "可选：自然语言指令，说明想找哪类页面" },
                "max_depth": { "type": "integer", "description": "探索深度 1-5，默认 1" },
                "max_breadth": { "type": "integer", "description": "每层最多跟随多少链接，默认 20" },
                "limit": { "type": "integer", "description": "总链接数上限，默认 50" },
                "select_paths": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "可选：只保留匹配这些正则的路径"
                },
                "exclude_paths": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "可选：排除匹配这些正则的路径"
                }
            },
            "required": ["url"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">地图</span><span>{{ url }}</span></div>"#
                    .into(),
            ),
            args_label: Some("获取 {{ url }} 的站点地图".into()),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct TavilyMap;

#[async_trait]
impl Tool for TavilyMap {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(map_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let url = str_arg(&input, "url").ok_or("缺少 url 参数")?;

        let mut body = json!({ "url": url });
        if let Some(v) = str_arg(&input, "instructions") {
            body["instructions"] = json!(v);
        }
        if let Some(v) = input.get("max_depth").and_then(|x| x.as_u64()) {
            body["max_depth"] = json!(v.clamp(1, 5));
        }
        if let Some(v) = input.get("max_breadth").and_then(|x| x.as_u64()) {
            body["max_breadth"] = json!(v.clamp(1, 500));
        }
        if let Some(v) = input.get("limit").and_then(|x| x.as_u64()) {
            body["limit"] = json!(v.max(1));
        }
        for key in ["select_paths", "exclude_paths"] {
            let list = str_list(&input, key);
            if !list.is_empty() {
                body[key] = json!(list);
            }
        }

        let v = post_json("/map", body).await?;

        // map 返回的是 URL 字符串数组（results），没有正文。
        let Some(urls) = v
            .get("results")
            .and_then(|r| r.as_array())
            .filter(|r| !r.is_empty())
        else {
            return Ok(format!("没有梳理出 {url} 的任何页面。"));
        };
        let mut out = format!("{url} 的页面清单（{} 条）：\n", urls.len());
        for u in urls {
            if let Some(s) = u.as_str() {
                out.push_str(&format!("- {s}\n"));
            }
        }
        Ok(out)
    }
}

/// crawl 的返回是 `[{url, raw_content}]`，统一拼成可读文本。
fn fmt_pages(v: &Value, verb: &str, fallback_url: &str) -> Result<String, String> {
    let base = v
        .get("base_url")
        .and_then(|x| x.as_str())
        .unwrap_or(fallback_url);
    let Some(rows) = v
        .get("results")
        .and_then(|r| r.as_array())
        .filter(|r| !r.is_empty())
    else {
        return Ok(format!("{verb} {base} 没有返回任何页面。"));
    };
    let mut out = format!("{verb} {base} 的结果（{} 页）：\n", rows.len());
    for r in rows {
        let u = r
            .get("url")
            .and_then(|x| x.as_str())
            .unwrap_or("(未知 URL)");
        let content = r.get("raw_content").and_then(|x| x.as_str()).unwrap_or("");
        out.push_str(&format!("\n### {u}\n{content}\n"));
    }
    Ok(out)
}
