//! 模型配置的读写：`providers.yaml` 的界面侧入口。
//!
//! 写路径有三件事必须一起做，否则会出现“文件改了但行为没变”的神奇 bug：
//!   1. 校验
//!   2. 原子落盘
//!   3. 热替换 `ModelResolver`

use crate::{config, AppState};
use axum::{extract::State, Json};
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
pub(crate) struct ProvidersConfigResp {
    /// 配置文件实际路径，方便用户知道去哪备份。
    path: String,
    providers: Vec<config::ProviderDef>,
}

/// GET /api/config/providers —— 读当前配置（含 api_key 明文）。
///
/// 桌面单机应用，服务只监听 localhost，与用户直接打开 yaml 看明文是同一威胁模型，
/// 所以不做脱敏；否则“改其他字段时把 key 误清空”的坑比泄露风险更实际。
pub(crate) async fn get_providers(State(state): State<Arc<AppState>>) -> Json<ProvidersConfigResp> {
    let resolver = state.model_resolver.read().await;
    let providers = resolver
        .providers_raw()
        .to_vec();
    Json(ProvidersConfigResp {
        path: config::providers_path().display().to_string(),
        providers,
    })
}

/// PUT /api/config/providers —— 整份替换并热生效。
pub(crate) async fn put_providers(
    State(state): State<Arc<AppState>>,
    Json(cfg): Json<config::ProvidersConfig>,
) -> Result<Json<serde_json::Value>, String> {
    config::validate(&cfg)?;

    let path = config::providers_path();
    config::save_config(&path, &cfg)?;

    // 落盘成功才换内存，避免“内存里是新的、文件是旧的”。
    let fresh = config::ModelResolver::from_config(cfg);
    let default_model = fresh.default_model_id.clone();
    *state.model_resolver.write().await = fresh;

    println!("✅ 模型配置已更新并落盘：{}", path.display());
    Ok(Json(serde_json::json!({
        "ok": true,
        "path": path.display().to_string(),
        "default": default_model,
    })))
}
