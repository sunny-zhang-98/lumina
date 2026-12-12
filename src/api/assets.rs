//! 图片素材的 HTTP 面：上传与取回。
//!
//! 上传与「发消息」是**两步**：图先传上来拿 `asset_id`，随后的
//! `POST /api/chat/message` 只带 id（见 `api::chat::post_message`）。
//! 这样消息接口的 body 依然是小的 JSON，不用背 multipart。

use axum::{
    body::Body,
    extract::{Multipart, Path},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// 单次上传的原始字节上限。与 `main.rs` 里 `DefaultBodyLimit` 是同一个数
/// —— 这里先挡住，免得把整个 body 读进内存才发现超了。
const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

/// POST /api/assets — 上传一张图，返回可引用的 `asset_id`。
///
/// 只接受 multipart 里的第一个带内容的文件字段。类型判断**不看** 客户端给的
/// `Content-Type` 和文件名，一律由 `assets::store` 解码后定。
pub(crate) async fn upload(mut multipart: Multipart) -> Result<Json<serde_json::Value>, Response> {
    let mut bytes: Option<Vec<u8>> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => return Err(bad_request(format!("解析上传内容失败：{e}"))),
        };
        // 只取第一个带内容的文件字段，其余忽略。
        if bytes.is_some() {
            continue;
        }
        let data = match field.bytes().await {
            Ok(b) => b,
            Err(e) => return Err(bad_request(format!("读取上传内容失败：{e}"))),
        };
        if data.len() > MAX_UPLOAD_BYTES {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("图片超过 {} MB", MAX_UPLOAD_BYTES / 1024 / 1024),
            )
                .into_response());
        }
        bytes = Some(data.to_vec());
    }

    let Some(bytes) = bytes else {
        return Err(bad_request("没有收到文件".to_string()));
    };

    let stored = crate::assets::store(&bytes).map_err(bad_request)?;
    Ok(Json(json!(stored)))
}

/// GET /api/assets/:id — 取回原图。
pub(crate) async fn get_asset(Path(id): Path<String>) -> Result<Response, Response> {
    let Some(bytes) = crate::assets::read(&id) else {
        return Err((StatusCode::NOT_FOUND, "asset not found").into_response());
    };

    // 类型看内容而不是看请求参数 —— 存在盘上的就是唯一的真相。
    let media_type = image::guess_format(&bytes)
        .ok()
        .and_then(media_type_of)
        .unwrap_or("application/octet-stream");

    Ok((
        [
            (header::CONTENT_TYPE, media_type),
            // 内容按 asset_id 永远不变，可以长缓存。
            (
                header::CACHE_CONTROL,
                "public, max-age=31536000, immutable",
            ),
        ],
        Body::from(bytes),
    )
        .into_response())
}

fn media_type_of(f: image::ImageFormat) -> Option<&'static str> {
    match f {
        image::ImageFormat::Png => Some("image/png"),
        image::ImageFormat::Jpeg => Some("image/jpeg"),
        image::ImageFormat::Gif => Some("image/gif"),
        image::ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

fn bad_request(msg: String) -> Response {
    (StatusCode::BAD_REQUEST, msg).into_response()
}
