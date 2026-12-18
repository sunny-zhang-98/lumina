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
