//! 图片素材的落盘与读取。
//!
//! 只做一件事：把一张图存成数据目录下的一个文件，并给 DB 一个可引用的 id。
//!
//! **为什么存文件不存 base64 进 DB**：`convert_messages` 每轮都要把整个会话读出来
//! 转一遍，base64 会让每条含图消息膨胀 33%，长会话直接拖垮。DB 里只留
//! `{type:image, asset_id, media_type, w, h}`，真正的字节在这里。
//!
//! 文件布局：`<data_dir>/images/<asset_id>`，无扩展名 —— 类型由调用方查到的
//! `media_type` 决定，文件名不承担语义（也避免客户端文件名带进来的路径穿越）。

use base64::Engine as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// 单张图落盘后的上限。超了在上传阶段就重编码，不把大图存进来。
pub const MAX_STORED_BYTES: usize = 5 * 1024 * 1024;

/// 图片长边上限。Anthropic 建议长边 ≤ 1568，超了模型侧也会缩，本地先缩省流量。
pub const MAX_EDGE: u32 = 1568;

/// 素材目录：`<data_dir>/images`。
pub fn dir() -> PathBuf {
    crate::config::data_dir().join("images")
}

/// 一次上传的结果。
#[derive(Debug, Clone, serde::Serialize)]
pub struct StoredAsset {
    pub asset_id: String,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub size: usize,
}

/// 校验并落盘一张图。
///
/// 校验顺序（每一步都不能省）：
/// 1. 用 `image` crate 解码成功 —— **不信 Content-Type、不信扩展名**，
///    能解码才算图；伪装的 HTML/脚本在这里就被挡掉。
/// 2. 超长边 / 超体积 → 重编码再存。
/// 3. 文件名用新 UUID，绝不用客户端给的名字。
/// 4. 原子写：先写 `.tmp` 再 rename，中途断电不会留下半个文件。
pub fn store(bytes: &[u8]) -> Result<StoredAsset, String> {
    if bytes.is_empty() {
        return Err("空文件".to_string());
    }

    // 解码即校验。
    let img = image::load_from_memory(bytes).map_err(|e| format!("不是可识别的图片（{e}）"))?;

    let (mut w, mut h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err("图片尺寸为 0".to_string());
    }
    if w < 16 || h < 16 {
        return Err(format!("图片太小（{w}×{h}），至少 16×16"));
    }

    let format = image::guess_format(bytes).map_err(|e| format!("认不出图片格式（{e}）"))?;
    let media_type = media_type_of(format).ok_or_else(|| "不支持的图片格式".to_string())?;

    let need_resize = w.max(h) > MAX_EDGE;
    let need_shrink = bytes.len() > MAX_STORED_BYTES;

    let (data, media_type): (Vec<u8>, &'static str) = if need_resize || need_shrink {
        // 保持比例缩到长边上限内。
        let scaled = if need_resize {
            let ratio = MAX_EDGE as f32 / w.max(h) as f32;
            let nw = ((w as f32) * ratio).round().max(1.0) as u32;
            let nh = ((h as f32) * ratio).round().max(1.0) as u32;
            w = nw;
            h = nh;
            img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3)
        } else {
            img
        };
        // 有透明通道存 PNG，否则存 JPEG（体积小得多）。
        let mut buf: Vec<u8> = Vec::new();
        if scaled.color().has_alpha() {
            scaled
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .map_err(|e| format!("重编码失败（{e}）"))?;
            (buf, "image/png")
        } else {
            scaled
                .to_rgb8()
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Jpeg)
                .map_err(|e| format!("重编码失败（{e}）"))?;
            (buf, "image/jpeg")
        }
    } else {
        (bytes.to_vec(), media_type)
    };

    if data.len() > MAX_STORED_BYTES {
        return Err(format!(
            "图片压缩后仍超过 {} MB",
            MAX_STORED_BYTES / 1024 / 1024
        ));
    }

    let asset_id = uuid::Uuid::new_v4().to_string();
    write_atomic(&path_of(&asset_id), &data)?;

    Ok(StoredAsset {
        asset_id,
        media_type: media_type.to_string(),
        width: w,
        height: h,
        size: data.len(),
    })
}

/// 读回原始字节。文件不在时返回 `None` —— 调用方决定是跳过还是报错。
pub fn read(asset_id: &str) -> Option<Vec<u8>> {
    // asset_id 必须是纯 UUID：它来自 DB 也来自请求体，直接拼路径会被 `../` 穿越。
    let id = uuid::Uuid::parse_str(asset_id).ok()?;
    std::fs::read(path_of(&id.to_string())).ok()
}

/// 读回并 base64 编码（发给 LLM 用）。
pub fn read_base64(asset_id: &str) -> Option<String> {
    let bytes = read(asset_id)?;
    Some(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// 素材文件路径。
fn path_of(asset_id: &str) -> PathBuf {
    dir().join(asset_id)
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("建目录失败（{}）: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("写临时文件失败: {e}"))?;
        f.write_all(data)
            .map_err(|e| format!("写临时文件失败: {e}"))?;
        f.sync_all().map_err(|e| format!("刷盘失败: {e}"))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("落盘��败: {e}"))
}

/// 图片格式 → MIME。
fn media_type_of(f: image::ImageFormat) -> Option<&'static str> {
    match f {
        image::ImageFormat::Png => Some("image/png"),
        image::ImageFormat::Jpeg => Some("image/jpeg"),
        image::ImageFormat::Gif => Some("image/gif"),
        image::ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

/// 估算一张图占多少 token：`宽×高/750`（Anthropic 的口径，近似）。
///
/// 上下文预算 / 截断判断要算上它，否则「图很多」的会话会被低估。
pub fn estimate_tokens(w: u32, h: u32) -> i64 {
    ((w as i64 * h as i64) / 750).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_image() {
        // 伪装成 PNG 的文本 —— 魔数判不过，必须在解码这一步被挡掉。
        let fake = b"<html>not an image</html>";
        assert!(store(fake).is_err());
    }

    #[test]
    fn asset_id_must_be_uuid() {
        // 路径穿越必须被挡在 `read` 门口。
        assert!(read("../../etc/passwd").is_none());
    }

    #[test]
    fn token_estimate_is_positive() {
        assert!(estimate_tokens(800, 600) > 0);
        assert_eq!(estimate_tokens(1, 1), 1);
    }
}
