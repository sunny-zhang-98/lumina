//! 经验系统内置工具集。
//!
//! 这些工具作用于**主系统自己的数据**（经验库），不是外部环境，所以它们是
//! **内置工具**而非插件 —— 注册在 `tools::create_registry()` 那一层，不下发到
//! 客户端。每个工具持一个 `DatabaseConnection` 克隆（`Tool::execute` 只有 `&self`，
//! 所以句柄必须在构造时注入）。
//!
//! 命名空间 `exp`；工具名如 `exp.search` / `exp.recommend`。

pub mod engine;

use crate::tools::{Tool, ToolDef, ToolRegistry};
use async_trait::async_trait;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::sync::{Arc, LazyLock};

/// 供各工具读取 JSON 参数的小助手。
fn str_arg(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn int_arg(input: &Value, key: &str) -> Option<i32> {
    input.get(key).and_then(|v| {
        v.as_i64()
            .map(|n| n as i32)
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    })
}

/// 读取 1-5 等级参数，缺省 3，超出范围夹取。
fn level_arg(input: &Value, key: &str) -> i16 {
    int_arg(input, key).unwrap_or(3).clamp(1, 5) as i16
}

/// 读取字符串数组参数（如标签）。
fn str_array_arg(input: &Value, key: &str) -> Vec<String> {
    input
        .get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `exp.search` — 关键词搜索目标和结论。
struct SearchTool {
    sea_db: DatabaseConnection,
}

#[async_trait]
impl Tool for SearchTool {
    fn def(&self) -> &ToolDef {
        static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
            name: "exp.search".into(),
            chinese_name: "搜索经验".into(),
            group: "经验.查询".into(),
            description: "在经验库中按关键词搜索行动和结论，返回匹配项及分数。".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "keyword": { "type": "string", "description": "搜索关键词，如「做饭」" }
                },
                "required": ["keyword"]
            }),
            params_html: String::new(),
            result_html: String::new(),
        });
        &DEF
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let keyword = str_arg(&input, "keyword");
        if keyword.trim().is_empty() {
            return Err("缺少 keyword 参数".into());
        }
        let goals = crate::repositories::experience::goal::list(&self.sea_db)
            .await
            .map_err(|e| e.to_string())?;
        let conclusions = crate::repositories::experience::conclusion::list(&self.sea_db, None, None, None)
            .await
            .map_err(|e| e.to_string())?;

        let mut hits: Vec<(f64, String)> = Vec::new();
        for g in &goals {
            let s = engine::match_score(&keyword, &g.title, &g.description, &[]);
            if s > 0.0 {
                hits.push((s, format!("[目标 #{}] {}", g.id, g.title)));
            }
        }
        for c in &conclusions {
            let s = engine::match_score(&keyword, &c.title, &c.description, &c.tags);
            if s > 0.0 {
                hits.push((s, format!("[结论 #{}] {}", c.id, c.title)));
            }
        }
        hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        hits.truncate(20);

        if hits.is_empty() {
            return Ok(format!("没有匹配「{keyword}」的目标或结论。"));
        }
        let mut out = format!("「{keyword}」的搜索结果：\n");
        for (s, line) in hits {
            out.push_str(&format!("- {line}（分数 {:.3}）\n", s));
        }
        Ok(out)
    }
}

/// `exp.add_conclusion` — 记录一个结论。
struct AddConclusionTool {
    sea_db: DatabaseConnection,
}

#[async_trait]
impl Tool for AddConclusionTool {
    fn def(&self) -> &ToolDef {
        static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
            name: "exp.add_conclusion".into(),
            chinese_name: "记录结论".into(),
            group: "经验.写入".into(),
            description: "把一个「总结出的经验结论」记入经验库。可附标签。".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "结论标题" },
                    "description": { "type": "string", "description": "补充说明" },
                    "tags": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "标签列表"
                    }
                },
                "required": ["title"]
            }),
            params_html: String::new(),
            result_html: String::new(),
        });
        &DEF
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let title = str_arg(&input, "title");
        if title.trim().is_empty() {
            return Err("缺少 title 参数".into());
        }
        let description = str_arg(&input, "description");
        let tags = str_array_arg(&input, "tags");
        let id = crate::repositories::experience::conclusion::add(
            &self.sea_db,
            title.trim(),
            &description,
            &tags,
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(format!("已记录结论 #{id}：{title}"))
    }
}


// ── 注册 ──────────────────────────────────────────────────────────────────

/// 把所有经验工具注册进 `registry`。由 `tools::create_registry` 调用。
pub fn register_all(registry: &ToolRegistry, sea_db: &DatabaseConnection) {
    let tools: Vec<Arc<dyn Tool>> = vec![
        Arc::new(SearchTool { sea_db: sea_db.clone() }),
        Arc::new(AddConclusionTool { sea_db: sea_db.clone() }),
    ];
    for tool in tools {
        if let Err(e) = registry.register(tool) {
            eprintln!("⚠️ 注册经验工具失败：{e}");
        }
    }
}
