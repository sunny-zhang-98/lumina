use crate::config;
use crate::models::trust;
use crate::AppState;
use axum::{extract::State, Json};
use std::sync::Arc;

/// 健康检查：GET /api/health
///
/// 顺带回带启动时的配置告警（如模型配置损坏后已备份重建），前端顶部弹一次。
pub(crate) async fn health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "config_warning": state.config_warning,
    }))
}

/// GET /api/providers — 返回所有提供商和模型列表（脱敏）
pub(crate) async fn list_providers(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<config::ProviderInfo>> {
    Json(state.model_resolver.read().await.provider_list.clone())
}

/// GET /api/trust-levels — 档位表本身。
///
/// 前端拿它渲染档位名与 tooltip 里的真实 token 数，而不是复刻一张表 ——
/// 复刻的那份必然和后端漂移。
pub(crate) async fn list_trust_levels() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "default_level": trust::DEFAULT_LEVEL,
        "levels": trust::TRUST_LEVELS,
    }))
}

