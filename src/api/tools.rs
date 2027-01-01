use crate::tools;
use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use std::sync::{LazyLock, Mutex};
use uuid::Uuid;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

fn bad(msg: &str) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, msg.to_string())
}

/// 元工具不进「工具库」这类面向用户的列表。
///
/// 它们由角色的「元工具」开关统一下发，露在这儿会让用户以为可以像普通工具
/// 一样勾选。用全名精确匹配，不按前缀猜。
///
/// 这里排除的是**全部**元工具，与当前 SOP 开没开哪个开关无关 —— 所以不走
/// `meta::api_names`（那是按开关算「该下发哪几个」的）。
const META_TOOLS: [&str; 4] = ["tool.list", "tool.detail", "tool.invoke", "tool.request"];

/// 可进面板的候选（元工具已滤掉），按工具定义拼成一条建议项。
///
/// `name` 是匹配和主显示用的英文名（`api_name`，下划线写法 —— 带点的内部名
/// 敲起来麻烦）；`chinese_name` 只做副标题展示，不参与匹配。
fn suggestion_of(t: std::sync::Arc<dyn crate::tools::Tool>, params: Value, use_count: i64, from_history: bool) -> Value {
    let def = t.def();
    serde_json::json!({
        "tool": def.name,
        "api_name": tools::to_api_name(&def.name),
        "chinese_name": def.chinese_name,
        "description": def.description,
        "parameters": def.parameters,
        "params": params,
        "use_count": use_count,
        "from_history": from_history,
    })
}

/// 工具候选的模糊匹配（fzf 那套 Smith-Waterman 打分，见 `nucleo-matcher`）。
///
/// 空关键字全过（返回 0），否则**只**匹配英文工具名（`:` 面板要打英文，
/// 中文拼音难打，所以中文名不参与匹配、只做展示）。命中的分数越大越靠前，
/// `None` = 不匹配。
fn match_score(kw: &str, name: &str) -> Option<i64> {
    if kw.is_empty() {
        return Some(0);
    }
    let pattern = Pattern::parse(kw, CaseMatching::Ignore, Normalization::Smart);
    let mut buf = Vec::new();
    let haystack = Utf32Str::new(name, &mut buf);
    let mut matcher = MATCHER.lock().unwrap_or_else(|e| e.into_inner());
    pattern.score(haystack, &mut matcher).map(i64::from)
}

/// 全局唯一的 matcher：构造一次、复用内部 scratch buffer。
static MATCHER: LazyLock<Mutex<Matcher>> = LazyLock::new(|| Mutex::new(Matcher::new(Config::DEFAULT)));

/// GET /api/tools
pub(crate) async fn list_tools(State(state): State<Arc<AppState>>) -> Json<Vec<serde_json::Value>> {
    let tools: Vec<_> = state
        .registry
        .all_names()
        .iter()
        .filter_map(|name| {
            let tool = state.registry.get(name)?;
            let def = tool.def();
            // 命名空间不属于内置的即为插件提供，前端据此分组展示
            let plugin_id = state.registry.plugin_id_of(&def.name);
            if META_TOOLS.contains(&name.as_str()) {
                return None;
            }
            Some(serde_json::json!({
                "name": def.name,
                "api_name": tools::to_api_name(&def.name),
                "chinese_name": def.chinese_name,
                "group": def.group,
                "description": def.description,
                "parameters": def.parameters,
                "tpl": def.tpl,
                "source": if plugin_id.is_some() {
                    "plugin"
                } else if def.name.starts_with("lua.") {
                    "lua"
                } else {
                    "builtin"
                },
                "plugin_id": plugin_id,
            }))
        })
        .collect();
    Json(tools)
}

// ── 输入框快捷执行 ────────────────────────────────────────────────────────

/// `POST /api/tools/run` 的请求体。
#[derive(Debug, Deserialize)]
pub(crate) struct RunBody {
    /// 工具要落到哪个会话里（工作目录 / 消息归属都从会话读）。
    session_id: String,
    /// 工具内部名（带点，如 `fs.read_file`）。
    tool: String,
    #[serde(default)]
    params: Value,
}

/// `POST /api/tools/run` —— 立刻跑一次工具，**不经过流程**。
///
/// 输入框里按 Enter 的那条路：成对写 `tool_use` / `tool_result` 到当前会话，
/// 不写任何 SOP 文件，不改流程位置。
///
/// 不落 `step_id` 会被记成 `NULL`（纯对话会话一样）—— 但也正因为计数按
/// `step_id` 聚合，这里必须用当前节点 id，否则这次调用不会被 `suggest` 数到。
/// 所以流程绑了 SOP 时取 `flow.current`，没绑就 `None`。
///
/// 审批**不问**：这是人在输入框里手敲的一次操作，和 `tool_call` 节点同一条路径。
/// 模型无法触发这条接口 —— 它没有对应的工具。
pub(crate) async fn run_tool(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RunBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;

    let Some(tool) = state.registry.get(&body.tool) else {
        return Err(bad(&format!("工具不存在: {}", body.tool)));
    };

    let params = if body.params.is_null() {
        serde_json::json!({})
    } else {
        body.params
    };
    // 参数不合 schema 就不发 —— 免得跑进工具里才报错，或者已经产生副作用。
    crate::agent::tool_exec::check_params(tool.def(), &params).map_err(|e| bad(&e))?;

    // 当前节点：有就带上（计数靠它），没有（纯对话会话 / 空场景）就 NULL。
    let step_id = state
        .runs
        .live(&session_id, &state)
        .await
        .current()
        .await
        .ok()
        .flatten()
        .and_then(|(_, s)| s.map(|s| s.id));

    crate::flow::executor::call_tool_once(&state, session_id, step_id, &body.tool, params)
        .await
        .map_err(|e| bad(&e))?;

    Ok(StatusCode::NO_CONTENT)
}

// ── `:` 面板：本节点常用工具 ──────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct SuggestQuery {
    /// 当前节点 id。决定「这个节点上用过哪些」。
    #[serde(default)]
    step_id: Option<String>,
    /// 关键字过滤（工具名 / 参数文本）。空 = 不过滤（面板一打开就要有东西）。
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

/// `GET /api/tools/suggest?step_id=&q=&limit=` —— 输入框 `:` 面板的候选。
///
/// 两处来源合并，按使用次数降序：
///
/// 1. `sop.yaml` 里本节点已存的 `tool_call` 节点（`from_history: false`）
/// 2. 该节点在 `messages` 里的 `tool_use` 历史（`from_history: true`，SQL 聚合）
///
/// 规则与 `instructions::suggest` 对齐：已存项不足 `limit` 时用别的补空位。
/// 但这里**`q` 为空也列** —— 面板一打开就得有东西，空列表等于没有入口。
///
/// `(tool, params)` 已存在于存盘节点时，历史项不重复返回；不满 `limit` 时
/// 再用全量工具列表补（`from_history: true`, `use_count: 0`）。
pub(crate) async fn suggest_tools(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<SuggestQuery>,
) -> Json<Value> {
    let limit = q.limit.unwrap_or(10).min(200);
    let kw = q.q.trim().to_lowercase();

    let mut items: Vec<(i64, Value)> = Vec::new();
    // 已返回的 `(内部工具名, 参数文本)`，三种来源共用一套去重。
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();

    let step_id = q.step_id.as_deref().and_then(|s| Uuid::parse_str(s).ok());

    fn push(
        items: &mut Vec<(i64, Value)>,
        seen: &mut std::collections::HashSet<(String, String)>,
        score: i64,
        t: std::sync::Arc<dyn crate::tools::Tool>,
        params: Value,
        use_count: i64,
        from_history: bool,
    ) {
        let key = (t.def().name.clone(), params.to_string());
        if seen.insert(key) {
            items.push((score, suggestion_of(t, params, use_count, from_history)));
        }
    }

    /// 节点自己写死的 `config.tool` / `config.params`（仅 `tool_call` 节点）。
    fn node_tool_of(state: &crate::AppState, step_id: Uuid) -> Option<(String, Value)> {
        let (sop_name, _) = state.sops.locate_step(step_id)?;
        let sop = state.sops.get(&sop_name)?;
        let node = sop.step(step_id)?;
        if node.r#type != crate::sop::spec::StepType::ToolCall {
            return None;
        }
        let tool = node.config.get("tool").and_then(|v| v.as_str())?.to_string();
        let params = node
            .config
            .get("params")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        Some((tool, params))
    }

    if let Some(step_id) = step_id {
        // ── 来源 1：本节点自己就是 tool_call 时，把它的固定参数放进候选 ──
        //
        // 「已存的 tool_call 节点」指的就是**当前节点**：它在 scene 文件里写死了
        // `config.tool` / `config.params`。别的节点上用过什么，那是别人的事。
        if let Some((tool, params)) = node_tool_of(&state, step_id) {
            if let Some(t) = state.registry.get(&tool) {
                if let Some(score) = match_score(&kw, &tools::to_api_name(&tool)) {
                    push(&mut items, &mut seen, score, t, params, 0, false);
                }
            }
        }

        // ── 来源 2：messages 里的 tool_use 历史（SQL 聚合） ──
        let usage = match crate::repositories::message::tool_usage(&state.sea_db, step_id).await {
            Ok(u) => u,
            Err(e) => {
                // 别静默吞掉 —— 否则「历史项一条都没补」和「查询炸了」在界面上
                // 长得一模一样，查起来只能靠猜。打一行日志，前端仍拿到补位结果。
                eprintln!("⚠️ [tools/suggest] tool_usage({step_id}) 查询失败: {e}");
                Vec::new()
            }
        };
        for u in usage {
            // 消息里存的是 API 名，还原成内部名（注册表里找不到就跳过 ——
            // 工具可能已经被删了）。
            let Some(internal) = state
                .registry
                .lookup_by_api_name(&u.tool)
                .map(|t| t.def().name.clone())
            else {
                continue;
            };
            let Some(t) = state.registry.get(&internal) else {
                continue;
            };
            let Some(score) = match_score(&kw, &tools::to_api_name(&internal)) else {
                continue;
            };
            push(&mut items, &mut seen, score, t, u.params, u.use_count, true);
        }
    }

    // 模糊匹配分数降序优先；同分按使用次数降序（来源 1 的 use_count 恒 0 ——
    // 它还没被调过，停在最后是合理的），再按工具名字典序。
    // kw 为空时 match_score 全给 0，等价于原来「只按使用次数」的排序。
    items.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| {
                let ca = a["use_count"].as_i64().unwrap_or(0);
                let cb = b["use_count"].as_i64().unwrap_or(0);
                cb.cmp(&ca)
            })
            .then_with(|| {
                a["tool"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["tool"].as_str().unwrap_or(""))
            })
    });

    // ── 补位：不全的话用全量工具列表填满 ──
    // 与 `instructions::suggest` 同一条规则：已存 / 历史不足 `limit` 时用别的补。
    // 这里是「这个工具库里还有哪些」，`use_count: 0`。
    for name in state.registry.all_names() {
        if items.len() >= limit {
            break;
        }
        if META_TOOLS.contains(&name.as_str()) {
            continue;
        }
        let Some(t) = state.registry.get(&name) else {
            continue;
        };
        let Some(score) = match_score(&kw, &tools::to_api_name(&name)) else {
            continue;
        };
        push(&mut items, &mut seen, score, t, serde_json::json!({}), 0, true);
    }

    items.truncate(limit);
    Json(Value::Array(items.into_iter().map(|(_, v)| v).collect()))
}

#[cfg(test)]
mod tests {
    use super::match_score;

    #[test]
    fn empty_keyword_matches_all_with_zero_score() {
        assert_eq!(match_score("", "fs_read_file"), Some(0));
    }

    #[test]
    fn underscore_optional() {
        // `readfile` 也要能命中 `fs_read_file`
        assert!(match_score("readfile", "fs_read_file").is_some());
        assert!(match_score("read_file", "fs_read_file").is_some());
    }

    #[test]
    fn subsequence_matches() {
        // fzf 式模糊匹配：`rf` 也能命中 `read_file`
        assert!(match_score("rf", "read_file").is_some());
    }

    #[test]
    fn case_insensitive() {
        assert!(match_score("FS", "fs_read_file").is_some());
    }

    #[test]
    fn unrelated_is_none() {
        assert_eq!(match_score("zzz", "fs_read_file"), None);
    }

    #[test]
    fn closer_match_scores_higher() {
        let a = match_score("read", "read_file").unwrap();
        let b = match_score("read", "fs_read_file").unwrap();
        assert!(a > b, "前缀命中应高于中间命中: {a} <= {b}");
    }
}
