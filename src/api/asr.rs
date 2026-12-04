//! `/asr/*` → FunASR 服务的反向代理。
//!
//! 语音转写服务（FunASR 的 OpenAI 兼容接口）跑在另一个进程、另一个端口上。
//! 让浏览器直连它会撞两堵墙：跨端口即跨源（CORS），以及把 `127.0.0.1:8000`
//! 写死进前端源码（换机器就得改代码）。所以由这个后端转发一道 ——
//! 前端只管请求同源的 `/asr/v1/audio/transcriptions`。
//!
//! **这个 handler 刻意不解析请求体。** 转写请求是 multipart 上传，音频几十 MB；
//! 任何 `Multipart` / `Bytes` 提取器都会把它整个读进内存。这里只搬流：
//! 入参是未消费的 `Request<Body>`，body 用 `Body::wrap_stream` 交给 reqwest，
//! 响应也照样流回去。整条路径上没有一个地方装得下整段音频。

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};

/// FunASR 服务地址。`ASR_URL` 可覆盖，默认本机 8000 —— 与该服务 `server.py`
/// 的默认端口一致。
fn asr_base() -> String {
    std::env::var("ASR_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string())
}

/// 转发 `/api/asr/{*rest}` 到 `{ASR_URL}/{rest}`。
pub async fn proxy(req: Request) -> Response {
    let path = req.uri().path();
    // 剥掉 `/api/asr` 前缀：前端的 `/api/asr/v1/...` 对应服务的 `/v1/...`
    let rest = path.strip_prefix("/api/asr").unwrap_or(path);
    let rest = if rest.is_empty() { "/" } else { rest };
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let url = format!("{}{}{}", asr_base(), rest, query);

    // 原样带上 Content-Type（multipart 的 boundary 在这一行里，丢了服务端就解不开），
    // 但不带 Host —— 那是发给本服务的，转发出去会让目标端困惑。
    let mut headers = HeaderMap::new();
    if let Some(ct) = req.headers().get(header::CONTENT_TYPE) {
        headers.insert(header::CONTENT_TYPE, ct.clone());
    }
    if let Some(accept) = req.headers().get(header::ACCEPT) {
        headers.insert(header::ACCEPT, accept.clone());
    }

    let method = req.method().clone();
    // `into_body()` 拿到的是还没被任何提取器消费的 body，转成字节流直接交给 reqwest。
    let body = reqwest::Body::wrap_stream(req.into_body().into_data_stream());

    let client = reqwest::Client::new();
    let upstream = match client
        .request(method, &url)
        .headers(headers)
        .body(body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            // 服务没起来是最常见的情况，说清地址 —— 否则前端只看到一个 502
            return (
                StatusCode::BAD_GATEWAY,
                format!("转写服务不可达（{url}）：{e}"),
            )
                .into_response();
        }
    };

    // 状态码和 Content-Type 照搬。**不照搬 content-length** ——
    // body 已经是流，长度交给下面这层按 chunked 重新决定。
    let status = upstream.status();
    let content_type = upstream.headers().get(header::CONTENT_TYPE).cloned();
    let stream = upstream.bytes_stream();

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    if let Some(ct) = content_type {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    resp
}
