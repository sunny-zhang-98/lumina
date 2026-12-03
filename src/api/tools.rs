use crate::tools;
use crate::AppState;
use axum::{extract::State, Json};
use std::sync::Arc;

/// GET /api/tools
pub(crate) async fn list_tools(State(state): State<Arc<AppState>>) -> Json<Vec<serde_json::Value>> {
    // 元工具不进工具库：它们由角色的「元工具」开关统一下发，露在这儿会让用户
    // 以为可以像普通工具一样勾选。用全名精确匹配，不按前缀猜。
    //
    // 这里要排除的是**全部**元工具，与当前 SOP 开没开哪个开关无关 ——
    // 所以不走 `meta::api_names`（那是按开关算「该下发哪几个」的）。
    const META: [&str; 4] = ["tool.list", "tool.detail", "tool.invoke", "tool.request"];
    let tools: Vec<_> = state
        .registry
        .all_names()
        .iter()
        .filter_map(|name| {
            if META.contains(&name.as_str()) {
                return None;
            }
            let tool = state.registry.get(name)?;
            let def = tool.def();
            // 命名空间不属于内置的即为插件提供，前端据此分组展示
            let plugin_id = state.registry.plugin_id_of(&def.name);
            Some(serde_json::json!({
                "name": def.name,
                // 同一工具在 LLM 侧的称呼（点号换成下划线）。落库的 tool_use 块里
                // 存的就是它 —— 前端重建历史时靠这个字段把 API 名翻回内部名。
                // 不做反向还原：`gitlab.create_issue` → `gitlab_create_issue`，
                // 把 `_` 换回 `.` 会拼成 `gitlab.create.issue`。
                "api_name": tools::to_api_name(&def.name),
                "chinese_name": def.chinese_name,
                // 面板分组（形如 "文件.读取"），空串 = 未声明，前端回落到命名空间
                "group": def.group,
                "description": def.description,
                "parameters": def.parameters,
                "params_html": def.params_html,
                "params_text": def.params_text,
                "result_html": def.result_html,
                // 插件提供的参数视图模板，前端在沙箱 iframe 内渲染
                "view_html": tool.view_html(),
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

