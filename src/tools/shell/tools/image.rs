//! 读图工具：把工作目录里的一张图片读给模型看。
//!
//! # 为什么单独一个工具，而不是让 `fs.read_file` 顺带读图
//!
//! `fs.read_file` 的语义是「读**文本**」。它对图片文件返回的是
//! `String::from_utf8_lossy` 出来的乱码 —— 那是**正确**的：模型看到乱码就该知道
//! 「这不是文本」。如果让它偷偷改读图，同一次调用返回的类型就取决于文件内容，
//! 模型没法从参数知道自己会拿到什么。
//!
//! 分开之后语义清晰：要文字用 `fs.read_file`，要图用 `fs.read_image`。
//!
//! # 为什么只返回一张
//!
//! 一张 1568×1568 的图约 3300 token。一次返回多张会瞬间吃掉上下文，而且模型
//! 自己完全知道要读哪几张 —— 让它多调几次，比替它批量塞进去更可控。
//!
//! # 默认不缩放
//!
//! 读图的主要用途是看清细节（截图、图表、文档）。缩放会把小字缩糊，而
//! **它根本不省 token** —— 服务端对长边超过 1568 的图本来就会自己缩了再算。
//! 所以只有撞上硬限制（体积 / 单边 8000px）才被迫缩，其余一律原图直送。
//! 想看清某块细节，用 `region` 裁出来读，而不是靠放大。

use super::require_str;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::{json, Value};

/// 读之前允许的原始文件大小上限。超了直接拒绝，不先读进内存再判断。
const MAX_SOURCE_BYTES: u64 = 20 * 1024 * 1024;

pub struct ReadImage;

#[async_trait]
impl Tool for ReadImage {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.read_image".into(),
            chinese_name: "读取图片".into(),
            group: "文件.读取".into(),
            description: "读取一张图片并**直接看到它的内容**（不是读文件名或元信息）。支持 PNG / JPEG / GIF / WebP，路径相对于工作目录。默认发送原图、不缩放，所以细节看得清。若整张图太大看不清局部，用 region 指定一小块再读一次（坐标用原图像素，摘要里会报原图尺寸）。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "图片路径（相对工作目录）" },
                    "region": {
                        "type": "object",
                        "description": "只读这一块区域。坐标是**原图像素**（摘要里会报原图宽高）。裁剪后默认不缩放，所以这是看清细节的手段。",
                        "properties": {
                            "x": { "type": "integer", "description": "左上角 x" },
                            "y": { "type": "integer", "description": "左上角 y" },
                            "w": { "type": "integer", "description": "宽度" },
                            "h": { "type": "integer", "description": "高度" }
                        },
                        "required": ["x", "y", "w", "h"]
                    },
                    "max_edge": {
                        "type": "integer",
                        "description": "把长边缩到这个像素数以内。省略或 0 = 不缩（推荐：缩放会丢失细节）。只有图太大、超出模型限制时才会被迫缩。"
                    },
                    "quality": {
                        "type": "integer",
                        "description": "JPEG 质量 1-100，默认 80。仅当图片需要重新编码且没有透明通道时生效；有透明通道会强制用 PNG。"
                    }
                },
                "required": ["path"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">读取图片</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#
                        .into(),
                ),
                args_label: Some("读取图片 {{ path }}".into()),
                ..Default::default()
            },
            resources: Vec::new(),
            write: false,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let display = require_str(&input, "path")?.to_string();
        let sandbox = super::sandbox_of(ctx)?;
        let abs = sandbox.resolve(&display)?;

        // 先看大小再读，别把 200MB 的东西读进内存才拒。
        let meta = std::fs::metadata(&abs).map_err(|e| format!("读取 {display} 失败: {e}"))?;
        if !meta.is_file() {
            return Err(format!("{display} 不是文件"));
        }
        if meta.len() > MAX_SOURCE_BYTES {
            return Err(format!(
                "图片太大（{:.1} MB），上限 {} MB",
                meta.len() as f64 / 1024.0 / 1024.0,
                MAX_SOURCE_BYTES / 1024 / 1024
            ));
        }

        let bytes = std::fs::read(&abs).map_err(|e| format!("读取 {display} 失败: {e}"))?;
        if bytes.is_empty() {
            return Err(format!("{display} 是空文件"));
        }

        // 裁剪区域用**原图坐标**。先解码才知道原图多大，所以顺序是
        // 解码 → 校验 region → 裁剪 → 缩放。
        let decoded =
            image::load_from_memory(&bytes).map_err(|e| format!("{display} 不是可识别的图片（{e}）"))?;
        let (orig_w, orig_h) = (decoded.width(), decoded.height());
        if orig_w == 0 || orig_h == 0 {
            return Err(format!("{display} 的尺寸为 0"));
        }

        // ── region：裁一块 ──
        // 坐标一律用原图像素：模型能在摘要里看到原图尺寸，给错了能自我纠正
        // （「x+w 超了 800」）。换成相对坐标反而失去这个反馈线索。
        //
        // `None` = 没裁，走「原字节直送」那条路（连重编码都省）。
        let (cropped, region_note) = match input.get("region") {
            None | Some(Value::Null) => (None, String::new()),
            Some(r) => {
                let (x, y, w, h) = (
                    require_u32(r, "x")?,
                    require_u32(r, "y")?,
                    require_u32(r, "w")?,
                    require_u32(r, "h")?,
                );
                if w == 0 || h == 0 {
                    return Err("region 的 w / h 必须大于 0".to_string());
                }
                if x.saturating_add(w) > orig_w || y.saturating_add(h) > orig_h {
                    return Err(format!(
                        "region 超出图片范围：要取 ({x},{y}) 起 {w}×{h}，\
                         但图片只有 {orig_w}×{orig_h}"
                    ));
                }
                (
                    Some(decoded.crop_imm(x, y, w, h)),
                    format!("裁取 ({x},{y}) {w}×{h}，"),
                )
            }
        };

        // ── 缩放 + 编码 ──
        // 默认 max_edge = 0 = **不缩**：读图的目的往往就是看清细节，
        // 无端缩到 1568 会让截图里的小字糊掉。只有超硬限制时才被迫缩。
        let max_edge = match input.get("max_edge").and_then(|v| v.as_u64()) {
            Some(0) | None => 0,
            Some(n) if n < 16 => {
                return Err("max_edge 太小（至少 16）；不想要缩放请省略或传 0".to_string())
            }
            Some(n) => n as u32,
        };
        let quality = input
            .get("quality")
            .and_then(|v| v.as_u64())
            .map(|q| q.clamp(1, 100) as u8)
            .unwrap_or(80);
        let opts = crate::assets::PrepareOpts { max_edge, quality };

        // 两条路：
        // - 没裁 → 直接递原始字节，不缩就逐字节原样返回
        // - 裁了 → 递 `DynamicImage`，省掉「编成 PNG 再解码回来」的往返
        let prepared = match cropped {
            None => crate::assets::prepare(&bytes, opts)?,
            Some(img) => crate::assets::prepare_image(img, opts)?,
        };

        let (w, h) = (prepared.w, prepared.h);
        let media_type = prepared.media_type;

        let size_note = if prepared.downscaled {
            format!("（已缩放到 {w}×{h}，细节可能丢失）")
        } else {
            String::new()
        };
        let kb = prepared.data.len() as f64 / 1024.0;
        let summary = format!(
            "图片 {display}，原图 {orig_w}×{orig_h}，{region_note}输出 {w}×{h}，\
             {media_type}，{kb:.0} KB{size_note}"
        );

        // 模型看不了图：只回文字，不把图塞进请求。塞了整轮会 400，
        // 而用户看到的是「工具成功但对话崩了」—— 最难排查的那种。
        //
        // 不报错而是照常返回摘要，是因为文件**确实读到了**：模型知道图在哪、
        // 多大、什么格式，可以据此去问用户或换个做法。
        if !ctx.vision {
            return Ok(ToolOutcome::text(format!(
                "{summary}\n（当前模型不支持图片输入，所以只提供了这些信息；\
                 需要看图请切换到支持视觉的模型）"
            )));
        }

        Ok(ToolOutcome::with_images(summary, vec![prepared]))
    }
}

/// 把裁出来的位图编码成字节，交给 `assets::prepare` 统一缩放。
///
/// 从 JSON 里取一个非负整数（region 的 x/y/w/h）。
fn require_u32(v: &Value, key: &str) -> Result<u32, String> {
    match v.get(key).and_then(|x| x.as_u64()) {
        Some(n) if n <= u32::MAX as u64 => Ok(n as u32),
        Some(_) => Err(format!("region.{key} 超出范围")),
        None => Err(format!("region 缺少 `{key}`，或它不是非负整数")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-image-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let d = std::fs::canonicalize(&d).unwrap();
        (
            ToolContext {
                session_id: "s".into(),
                tool_use_id: "t1".into(),
                workspace_root: Some(d.to_string_lossy().into_owned()),
                staging: Default::default(),
                // 默认按「模型能看图」测 —— 读图工具的主路径就是这个。
                // 「模型看不了图」是另一条独立分支，见 `visionless_degrades_to_text`。
                vision: true,
                ..Default::default()
            },
            d,
        )
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([10, 120, 200]));
        let mut buf = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    }

    #[tokio::test]
    async fn reads_a_png_and_returns_one_image() {
        let (c, d) = ctx("ok");
        std::fs::write(d.join("a.png"), png(64, 48)).unwrap();

        let out = ReadImage
            .execute_with(json!({"path":"a.png"}), &c)
            .await
            .unwrap();
        assert_eq!(out.images.len(), 1, "只返回一张图");
        assert_eq!(out.images[0].media_type, "image/png");
        assert!(!out.images[0].data.is_empty());
        assert!(
            out.content.contains("64×48"),
            "摘要要带上尺寸: {}",
            out.content
        );
        assert!(out.content.contains("a.png"));
    }

    /// **默认不缩** —— 这是本工具的核心取向：读图是为了看清细节，
    /// 而缩放根本不省 token（服务端反正会缩到 1568 再算）。
    #[tokio::test]
    async fn default_does_not_resize() {
        let (c, d) = ctx("noresize");
        std::fs::write(d.join("big.png"), png(3000, 1000)).unwrap();

        let out = ReadImage
            .execute_with(json!({"path":"big.png"}), &c)
            .await
            .unwrap();
        let decoded = image::load_from_memory(&out.images[0].data).unwrap();
        assert_eq!(decoded.width(), 3000, "默认必须保原尺寸，不许缩");
        assert_eq!(decoded.height(), 1000);
        assert!(!out.images[0].downscaled, "没缩就不该重编码");
    }

    /// 显式传 `max_edge` 才缩，且比例要保持。
    #[tokio::test]
    async fn explicit_max_edge_downscales() {
        let (c, d) = ctx("maxedge");
        std::fs::write(d.join("big.png"), png(3000, 1000)).unwrap();

        let out = ReadImage
            .execute_with(json!({"path":"big.png","max_edge":1568}), &c)
            .await
            .unwrap();
        let decoded = image::load_from_memory(&out.images[0].data).unwrap();
        assert_eq!(decoded.width(), 1568);
        assert_eq!(decoded.height(), 523, "比例要保持");
        assert!(out.images[0].downscaled);
        assert!(out.content.contains("细节可能丢失"), "缩了就要提示: {}", out.content);
    }

    /// `max_edge: 0` 与省略等价 —— 都是「不缩」。
    #[tokio::test]
    async fn max_edge_zero_means_no_scale() {
        let (c, d) = ctx("zero");
        std::fs::write(d.join("a.png"), png(2000, 500)).unwrap();
        let out = ReadImage
            .execute_with(json!({"path":"a.png","max_edge":0}), &c)
            .await
            .unwrap();
        let decoded = image::load_from_memory(&out.images[0].data).unwrap();
        assert_eq!(decoded.width(), 2000);
    }

    /// region 按**原图坐标**裁一块，裁剪后不缩放 —— 这是看清细节的手段。
    #[tokio::test]
    async fn region_crops_by_original_coordinates() {
        let (c, d) = ctx("region");
        // 左半红、右半蓝，裁左半就能验证位置对不对
        let img = image::RgbImage::from_fn(200, 100, |x, _| {
            if x < 100 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let mut buf = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(d.join("lr.png"), buf).unwrap();

        let out = ReadImage
            .execute_with(
                json!({"path":"lr.png","region":{"x":0,"y":0,"w":100,"h":100}}),
                &c,
            )
            .await
            .unwrap();
        let decoded = image::load_from_memory(&out.images[0].data).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (100, 100));
        // 裁左半 → 全是红的
        assert_eq!(decoded.to_rgb8().get_pixel(50, 50), &image::Rgb([255, 0, 0]));
        // 裁剪必然重编码，但那是**无损 PNG**，没缩小 —— 不该报「细节可能丢失」
        assert!(!out.images[0].downscaled, "裁剪不等于缩小");
        assert!(!out.content.contains("细节可能丢失"), "{}", out.content);
        assert!(out.content.contains("裁取 (0,0) 100×100"), "{}", out.content);
    }

    /// region 越界要说清「要的」和「有的」，模型据此能自我纠正。
    #[tokio::test]
    async fn region_out_of_range_is_rejected() {
        let (c, d) = ctx("oob");
        std::fs::write(d.join("a.png"), png(100, 100)).unwrap();
        let err = ReadImage
            .execute_with(
                json!({"path":"a.png","region":{"x":80,"y":0,"w":50,"h":50}}),
                &c,
            )
            .await
            .unwrap_err();
        assert!(err.contains("超出图片范围"), "{err}");
        assert!(err.contains("100×100"), "要报原图尺寸: {err}");
    }

    /// region 缺字段 / 零尺寸都要报清楚，不能静默裁出个空图。
    #[tokio::test]
    async fn region_with_bad_fields_is_rejected() {
        let (c, d) = ctx("badregion");
        std::fs::write(d.join("a.png"), png(100, 100)).unwrap();
        for bad in [
            json!({"path":"a.png","region":{"x":0,"y":0,"w":10}}),          // 缺 h
            json!({"path":"a.png","region":{"x":0,"y":0,"w":0,"h":10}}),     // 零宽
            json!({"path":"a.png","region":{"x":-1,"y":0,"w":10,"h":10}}),   // 负数
        ] {
            let err = ReadImage.execute_with(bad.clone(), &c).await.unwrap_err();
            assert!(err.contains("region"), "{bad} 应报 region 问题: {err}");
        }
    }

    /// 不是图就得说清不是图，而且不能把乱码当结果返回。
    #[tokio::test]
    async fn non_image_is_rejected() {
        let (c, d) = ctx("bad");
        std::fs::write(d.join("notes.txt"), "hello world").unwrap();
        let err = ReadImage
            .execute_with(json!({"path":"notes.txt"}), &c)
            .await
            .unwrap_err();
        assert!(err.contains("不是可识别的图片"), "{err}");
    }

    #[tokio::test]
    async fn missing_file_is_rejected() {
        let (c, _d) = ctx("missing");
        let err = ReadImage
            .execute_with(json!({"path":"nope.png"}), &c)
            .await
            .unwrap_err();
        assert!(err.contains("nope.png"), "{err}");
    }

    #[tokio::test]
    async fn sandbox_escape_is_denied() {
        let (c, _d) = ctx("escape");
        for p in ["../../etc/passwd", "/etc/passwd"] {
            let err = ReadImage
                .execute_with(json!({"path":p}), &c)
                .await
                .unwrap_err();
            assert!(
                err.contains("..") || err.contains("工作目录") || err.contains("无法访问"),
                "`{p}` 应被沙箱拒绝: {err}"
            );
        }
    }

    #[tokio::test]
    async fn directory_is_rejected() {
        let (c, d) = ctx("dir");
        std::fs::create_dir(d.join("sub")).unwrap();
        let err = ReadImage
            .execute_with(json!({"path":"sub"}), &c)
            .await
            .unwrap_err();
        assert!(err.contains("不是文件"), "{err}");
    }

    /// 模型看不了图时只回文字，**不能**把图塞回去 —— 塞了整轮请求会 400。
    /// 也不能直接报错：文件确实读到了，模型该知道图在哪多大。
    #[tokio::test]
    async fn visionless_degrades_to_text() {
        let (mut c, d) = ctx("novision");
        c.vision = false;
        std::fs::write(d.join("a.png"), png(32, 32)).unwrap();

        let out = ReadImage
            .execute_with(json!({"path":"a.png"}), &c)
            .await
            .unwrap();
        assert!(out.images.is_empty(), "不支持视觉时不能返回图块");
        assert!(out.content.contains("32×32"), "摘要信息要保留: {}", out.content);
        assert!(
            out.content.contains("不支持图片"),
            "要说明为什么只给了文字: {}",
            out.content
        );
    }

    /// 直接 `execute` 必须失败 —— 它拿不到工作目录。
    #[tokio::test]
    async fn plain_execute_refuses_without_session() {
        assert!(ReadImage.execute(json!({"path":"a.png"})).await.is_err());
    }
}
