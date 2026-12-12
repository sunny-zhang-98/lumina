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

/// 「建议」长边。Anthropic 说超过 1568 服务端会自己缩了再算 token，
/// 所以它**不是硬限制**，只用于上传（控制存储成本）。
///
/// `fs.read_image` 默认**不缩** —— 那会把截图的字缩糊，而看截图正是读图的主用途。
pub const MAX_EDGE: u32 = 1568;

/// 单边像素硬上限。超过模型侧直接拒收（Anthropic 是 8000），所以**必须**缩。
/// 与 [`MAX_EDGE`] 不是一回事：那个是可选的画质策略，这个是硬限制。
pub const MAX_HARD_EDGE: u32 = 8000;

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

/// 一张已经解码、校验、（必要时）缩放重编码好的图 —— 就差写盘。
///
/// 与写盘分开，是因为**调用方往往还没决定要不要存**：`fs.read_image` 先把图
/// 回给模型，落库是 agent 层稍后的事。以前两处各写一遍「缩放 + 重编码」，
/// 现在都走 [`prepare`]。
#[derive(Debug, Clone)]
pub struct PreparedImage {
    pub data: Vec<u8>,
    pub media_type: &'static str,
    pub w: u32,
    pub h: u32,
    /// 是否**缩小**过。只有它才意味着「细节可能丢失」，摘要据此提示。
    ///
    /// 注意和「重编码」区分：裁剪产物必然要重编码（没有原始字节），
    /// 但那是无损 PNG，细节一点没丢，不该提示警告。所以判据是缩小，不是编码。
    pub downscaled: bool,
}

/// 处理图片时的可选策略。
#[derive(Debug, Clone, Copy)]
pub struct PrepareOpts {
    /// 长边上限。**`0` = 不缩**，只在撞上硬限制（体积 / [`MAX_HARD_EDGE`]）时才缩。
    pub max_edge: u32,
    /// JPEG 质量 1..=100。只对无透明通道的图生效 —— 有 alpha 会强制存 PNG，
    /// 转 JPEG 会把透明变成黑块。
    pub quality: u8,
}

impl Default for PrepareOpts {
    /// 默认**不缩**、质量 80。给「看图」场景用：保真优先。
    fn default() -> Self {
        Self {
            max_edge: 0,
            quality: 80,
        }
    }
}

impl PrepareOpts {
    /// 上传接口用的策略：缩到 [`MAX_EDGE`]，控制存储成本。
    pub fn for_upload() -> Self {
        Self {
            max_edge: MAX_EDGE,
            quality: 80,
        }
    }
}

/// 解码 + 校验 + （必要时）缩放重编码。**不写盘。**
///
/// 缩不缩，按优先级：
/// 1. **硬限制** —— 超 [`MAX_STORED_BYTES`] 或单边超 [`MAX_HARD_EDGE`]，必须缩，
///    否则请求会被模型侧拒掉。
/// 2. **调用方要求** —— `opts.max_edge > 0` 且长边超了。
/// 3. 其余情况**原样返回，连重编码都不做**。这点很重要：不必要的重编码既损失
///    画质又浪费时间，GIF 动图还会被压成静态首帧。
pub fn prepare(bytes: &[u8], opts: PrepareOpts) -> Result<PreparedImage, String> {
    if bytes.is_empty() {
        return Err("空文件".to_string());
    }

    // 解码即校验：**不信 Content-Type、不信扩展名**，能解码才算图。
    // 伪装的 HTML / 脚本在这里就被挡掉。
    let img = image::load_from_memory(bytes).map_err(|e| format!("不是可识别的图片（{e}）"))?;

    let format = image::guess_format(bytes).map_err(|e| format!("认不出图片格式（{e}）"))?;
    let media_type = media_type_of(format).ok_or_else(|| "不支持的图片格式".to_string())?;

    prepare_decoded(img, media_type, Some(bytes), opts)
}

/// 已经解码好的图直接处理。
///
/// 给**裁剪**用：`crop_imm` 产出的是 `DynamicImage`，没有原始字节。
/// 绕道 [`prepare`] 就得先编成 PNG 再解码回来 —— 对 4000×3000 的图是纯浪费。
pub fn prepare_image(img: image::DynamicImage, opts: PrepareOpts) -> Result<PreparedImage, String> {
    // 没有来源格式可言，按 PNG 记（编码时也用 PNG）。
    prepare_decoded(img, "image/png", None, opts)
}

/// 已经解码好的图直接处理 —— 省掉「编码回字节再解一次」的往返。
///
/// 裁剪出来的图（`DynamicImage`）走这里：它没有「原始字节」可复用，
/// 绕道 [`prepare`] 就得先编成 PNG 再解码回来，对 4000×3000 的图纯属浪费。
///
/// `raw` 是「可复用的原始编码字节」。不缩放时直接返回它（连编码都省），
/// 没有就现编 —— 传 `None`。
fn prepare_decoded(
    img: image::DynamicImage,
    media_type: &'static str,
    raw: Option<&[u8]>,
    opts: PrepareOpts,
) -> Result<PreparedImage, String> {
    let (orig_w, orig_h) = (img.width(), img.height());
    if orig_w == 0 || orig_h == 0 {
        return Err("图片尺寸为 0".to_string());
    }
    // 只拒 0 尺寸，**不设最小边长**：8×8 的 sprite 是完全合法的图片，
    // 拿边长猜「是不是垃圾」会误伤。滥用由 `MAX_STORED_BYTES` 兜底。

    let src_len = raw.map(|b| b.len()).unwrap_or(0);

    // 该缩到多大？
    let over_hard = orig_w.max(orig_h) > MAX_HARD_EDGE || src_len > MAX_STORED_BYTES;
    let asked = opts.max_edge > 0 && orig_w.max(orig_h) > opts.max_edge;
    let target_edge = if over_hard {
        // 硬限制优先，且不能比调用方要求的更宽松（体积超了就得真的压下来）。
        if asked {
            opts.max_edge
        } else {
            MAX_EDGE
        }
    } else if asked {
        opts.max_edge
    } else {
        0
    };

    if target_edge == 0 {
        return match raw {
            // 不缩、有原始字节 → 逐字节原样返回，不解码也不再编码。
            Some(b) => Ok(PreparedImage {
                data: b.to_vec(),
                media_type,
                w: orig_w,
                h: orig_h,
                downscaled: false,
            }),
            // 不缩、但没有原始字节（裁剪产物）→ 必须编码一次，用 PNG 无损。
            None => Ok(PreparedImage {
                data: encode_png(&img)?,
                media_type: "image/png",
                w: orig_w,
                h: orig_h,
                downscaled: false,
            }),
        };
    }

    let ratio = target_edge as f32 / orig_w.max(orig_h) as f32;
    let nw = ((orig_w as f32) * ratio).round().max(1.0) as u32;
    let nh = ((orig_h as f32) * ratio).round().max(1.0) as u32;
    let scaled = img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3);

    // 有透明通道存 PNG（质量参数对它没意义）；否则存 JPEG（体积小得多）。
    let mut buf: Vec<u8> = Vec::new();
    let media_type: &'static str = if scaled.color().has_alpha() {
        scaled
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .map_err(|e| format!("重编码失败（{e}）"))?;
        "image/png"
    } else {
        let mut enc =
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, opts.quality.clamp(1, 100));
        enc.encode_image(&scaled)
            .map_err(|e| format!("重编码失败（{e}）"))?;
        "image/jpeg"
    };

    Ok(PreparedImage {
        data: buf,
        media_type,
        w: nw,
        h: nh,
        downscaled: true,
    })
}

/// PNG 编码（无损）。裁剪产物没有原始字节可复用，只能编一次。
fn encode_png(img: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut buf: Vec<u8> = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| format!("PNG 编码失败（{e}）"))?;
    Ok(buf)
}

/// 把一张**已经处理好**的图写盘，返回可引用的 id。
///
/// 只写盘，不再解码 —— 调用方手里的字节就是要存的那份。
pub fn store_prepared(img: &PreparedImage) -> Result<StoredAsset, String> {
    if img.data.is_empty() {
        return Err("空文件".to_string());
    }
    if img.data.len() > MAX_STORED_BYTES {
        return Err(format!(
            "图片有 {:.1} MB，超过 {} MB 上限",
            img.data.len() as f64 / 1024.0 / 1024.0,
            MAX_STORED_BYTES / 1024 / 1024
        ));
    }

    // 文件名用新 UUID，绝不用客户端给的名字（避免路径穿越）。
    let asset_id = uuid::Uuid::new_v4().to_string();
    // 原子写：先 `.tmp` 再 rename，中途断电不会留下半个文件。
    write_atomic(&path_of(&asset_id), &img.data)?;

    Ok(StoredAsset {
        asset_id,
        media_type: img.media_type.to_string(),
        width: img.w,
        height: img.h,
        size: img.data.len(),
    })
}

/// 校验并落盘一张图（上传接口用）。
///
/// 等价于 `store_prepared(&prepare(bytes, PrepareOpts::for_upload())?)`。
/// 上传缩到 [`MAX_EDGE`] 省磁盘；读图走 `prepare` 的默认值（**不缩**）。
pub fn store(bytes: &[u8]) -> Result<StoredAsset, String> {
    store_prepared(&prepare(bytes, PrepareOpts::for_upload())?)
}

/// 读回原始字节。文件不在时返回 `None` —— 调用方决定是跳过还是报错。
pub fn read(asset_id: &str) -> Option<Vec<u8>> {
    // asset_id 必须是纯 UUID：它来自 DB 也来自请求体，直接拼路径会被 `../` 穿越。
    let id = uuid::Uuid::parse_str(asset_id).ok()?;
    std::fs::read(path_of(&id.to_string())).ok()
}

/// 读回并 base64 编码（发给 LLM 用）。
pub fn read_base64(asset_id: &str) -> Option<String> {
    Some(encode_base64(&read(asset_id)?))
}

/// base64 编码。
///
/// 给「字节已经在手里」的场合用 —— 工具刚写盘的那份图就是，直接编即可。
/// 绕道 [`read_base64`] 会**多一次磁盘读**，而 `store_prepared` 是逐字节原样
/// 写盘的（见 `store_prepared_writes_exactly_the_bytes`），读回来不可能得到别的东西。
pub fn encode_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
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
///
/// **全项目只此一份**：上传接口（`api::assets`）、用户发图（`api::chat`）、
/// 工具读图都靠它。以前散在三处，改一处漏两处就会让同一张图在不同链路上
/// 报不同的 media_type。
pub fn media_type_of(f: image::ImageFormat) -> Option<&'static str> {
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

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([1, 2, 3]));
        let mut buf = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    }

    /// 默认（`max_edge = 0`）**原样返回，连重编码都不做**。
    ///
    /// 这条钉住「读图保真」这个取向：不必要的重编码既掉画质又费时间，
    /// GIF 动图还会被压成静态首帧。
    #[test]
    fn prepare_default_is_passthrough() {
        let bytes = png(3000, 1000);
        let out = prepare(&bytes, PrepareOpts::default()).unwrap();
        assert_eq!((out.w, out.h), (3000, 1000));
        assert!(!out.downscaled);
        assert_eq!(out.data, bytes, "没缩就该逐字节原样返回");
    }

    /// 传了 `max_edge` 才缩，且比例保持。
    #[test]
    fn prepare_resizes_when_asked() {
        let out = prepare(
            &png(3000, 1000),
            PrepareOpts {
                max_edge: 1500,
                quality: 80,
            },
        )
        .unwrap();
        assert_eq!(out.w, 1500);
        assert_eq!(out.h, 500);
        assert!(out.downscaled);
    }

    /// 上传策略：缩到 `MAX_EDGE`，控制存储成本。
    #[test]
    fn upload_policy_shrinks_to_max_edge() {
        let stored = store(&png(3000, 1000)).unwrap();
        assert_eq!((stored.width, stored.height), (MAX_EDGE, 523));
    }

    /// 小图上传不动它 —— 别为了「统一」把 200×200 也重编码一遍。
    #[test]
    fn upload_policy_leaves_small_images_alone() {
        let stored = store(&png(200, 200)).unwrap();
        assert_eq!((stored.width, stored.height), (200, 200));
    }

    /// `store_prepared` 只写盘不解码：传进来的字节就是要存的那份。
    #[test]
    fn store_prepared_writes_exactly_the_bytes() {
        let img = PreparedImage {
            data: png(64, 64),
            media_type: "image/png",
            w: 64,
            h: 64,
            downscaled: false,
        };
        let stored = store_prepared(&img).unwrap();
        assert_eq!(read(&stored.asset_id).unwrap(), img.data, "落盘字节必须一致");
        assert_eq!((stored.width, stored.height), (64, 64));
    }
}
