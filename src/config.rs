use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ── 数据目录 ──────────────────────────────────────────────────────────────
//
// 配置、数据库、日志等一切“用户的东西”都放这里。
// 绝不能是当前工作目录：macOS 的 `.app` 和 Windows 的 `Program Files`
// 对普通用户是只读的，写进去就是一个启动即崩的 bug。

/// 应用名。平台数据目录名（`~/.local/share/<APP_NAME>`）、SQLite 文件名
/// （`<APP_NAME>.db`）、容器用户 / 镜像名都从这里派生 —— 改名只需动这一处。
pub const APP_NAME: &str = "lumina";

/// 数据目录下 SQLite 库的文件名，由 [`APP_NAME`] 拼出。
pub fn db_file() -> String {
    format!("{APP_NAME}.db")
}

/// 定位数据目录的环境变量名（容器 / 便携部署 / 测试用）。
pub const DATA_DIR_ENV: &str = "LUMINA_DATA_DIR";

/// 强制指定运行模式的开关：`dev` / `prod`（也接受 `development` / `production`）。
///
/// 不设时按构建类型判断（`cargo run` = debug = 开发模式）。
/// 设了就能在 debug 构建里跑正式模式（真实数据目录 + `~/.lumina/sops`）。
pub const MODE_ENV: &str = "LUMINA_MODE";

/// 开发模式（`cargo run`）下把数据目录整个挪到这里，不污染真实用户数据。
///
/// 这是**项目内**的目录（相对仓库根），只用于本地开发。
pub const DEV_ROOT: &str = ".lumina-dev";

/// 当前是不是开发模式。
///
/// 优先级：
/// 1. 环境变量 `LUMINA_MODE`（`dev` / `prod`，大小写不敏感）
/// 2. 兜底看构建类型：`debug_assertions` 才对应「`cargo run` / `cargo build`」，
///    `cfg!(debug)` 不是 —— 后者只是「有没有调试信息」，release 带 debuginfo 时也为真。
///
/// 值不认识时忽略该变量并打一条警告，回落到构建类型判断。
pub fn is_dev() -> bool {
    match std::env::var(MODE_ENV) {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "dev" | "development" => true,
            "prod" | "production" => false,
            other => {
                eprintln!("⚠️ {MODE_ENV}={other:?} 不认识（只支持 dev / prod），按构建类型判断");
                cfg!(debug_assertions)
            }
        },
        Err(_) => cfg!(debug_assertions),
    }
}

/// 仓库根目录（编译期常量）。
///
/// 只在开发模式下用：`cargo run` 时它就是项目的绝对路径，`.lumina-dev` 落在
/// 仓库里，加进 `.gitignore` 即可。
fn dev_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DEV_ROOT)
}

/// 解析顺序：
///
/// 1. `LUMINA_DATA_DIR` 环境变量（便携部署 / 测试用）——**优先级最高**，开发模式也尊重它
/// 2. 开发模式（见 [`is_dev`]，可用 `LUMINA_MODE=prod` 覆盖）→ `<仓库根>/.lumina-dev`（见 [`DEV_ROOT`]）
/// 3. 系统约定目录（Linux `~/.local/share/lumina`、macOS `~/Library/Application Support/lumina`、
///    Windows `%APPDATA%\lumina`）
/// 4. 都没有 → 退回当前目录，并打一条警告
///
/// 目录不存在时会建出来。
pub fn data_dir() -> PathBuf {
    let dir = match std::env::var(DATA_DIR_ENV) {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ if is_dev() => dev_dir(),
        _ => system_data_dir(),
    };

    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("⚠️ 无法创建数据目录 {}（{e}），退回当前目录", dir.display());
        return PathBuf::from(".");
    }
    dir
}

/// SOP 根目录。
///
/// **它是独立的一套规则，不跟着数据目录走**：正式模式下固定是 `~/.lumina/sops`。
/// 开发模式下才落到 `<仓库根>/.lumina-dev/sops`，免得调试时读写用户真实 SOP。
/// 模式同样受 `LUMINA_MODE` 控制，见 [`is_dev`]。
pub fn sops_dir() -> PathBuf {
    if is_dev() {
        dev_dir().join("sops")
    } else {
        home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".lumina")
            .join("sops")
    }
}

/// 家目录。取不到返回 `None`（调用方各自决定怎么退化）。
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 各平台约定目录。拿不到就退回当前目录（只有极端情况会走到）。
fn system_data_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);

    let Some(home) = home else {
        eprintln!("⚠️ 认不出家目录，数据目录退回当前目录");
        return PathBuf::from(".");
    };

    if cfg!(target_os = "windows") {
        // %APPDATA% 优先；没有就用 ~\AppData\Roaming
        std::env::var_os("APPDATA")
            .map(|p| PathBuf::from(p).join(APP_NAME))
            .unwrap_or_else(|| home.join("AppData").join("Roaming").join(APP_NAME))
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join(APP_NAME)
    } else {
        // Linux：遵守 XDG 约定
        std::env::var_os("XDG_DATA_HOME")
            .map(|p| PathBuf::from(p).join(APP_NAME))
            .unwrap_or_else(|| home.join(".local").join("share").join(APP_NAME))
    }
}

// ── 配置文件类型 ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProvidersConfig {
    pub providers: Vec<ProviderDef>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProviderDef {
    pub id: String,
    pub label: String,
    pub base_url: String,
    /// 明文，或 `${ENV_NAME}` 形式的环境变量引用。
    #[serde(default)]
    pub api_key: String,
    pub models: Vec<ModelDef>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelDef {
    pub id: String,    // e.g. "deepseek-chat"
    pub label: String, // e.g. "DeepSeek V3"
    /// 模型类别，缺省 = chat；`embedding` 用于向量化（场景相似检索）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// 是否接受图片输入。缺省 = `false`。
    ///
    /// 默认关而不是开：认错方向的代价不对称 —— 把不支持图的模型当支持，
    /// 用户要等一整个请求打过去才发现 400；判成不支持，最多是暂时用不了
    /// 一个其实能用的模型，改一行配置就好。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vision: bool,
}

// ── 运行时索引结构 ────────────────────────────────────────────────────────

/// 全局唯一 model_id = "provider_id:model_id"
pub type ModelId = String;

#[derive(Debug, Clone)]
pub struct ModelResolver {
    /// model_id -> (base_url, api_key, api_model_name, provider_label, model_label)
    models: HashMap<ModelId, ModelEntry>,

    /// 第一个 provider 的第一个 model，作为系统默认
    pub default_model_id: ModelId,
    /// 标记为 `kind: embedding` 的模型（全局第一个），供 /api/embed 用。
    /// 没有显式标 embedding 时回落到 default_model_id（保持旧行为）。
    #[allow(dead_code)]
    pub embedding_model_id: ModelId,
    /// 前端用的列表（脱敏，不包含 api_key）
    pub provider_list: Vec<ProviderInfo>,
    /// 原始配置（含 api_key）。设置页读它来回填，不在上面脱敏的列表里。
    raw: Vec<ProviderDef>,
}

#[derive(Debug, Clone)]
pub struct ModelEntry {
    pub base_url: String,
    pub api_key: String,
    /// 发给 API 的 model 参数值（即 provider 中 model.id 原值）
    pub api_model_name: String,
    /// 是否接受图片输入。带图的消息发往 `vision == false` 的模型时提前拒绝，
    /// 不让用户等一整轮才发现 400。
    pub vision: bool,
    /// 下面两个是展示用的标签，落库/日志回显时可能用到；
    /// 目前运行期没有读，先留着不删。
    #[allow(dead_code)]
    pub provider_label: String,
    #[allow(dead_code)]
    pub model_label: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProviderInfo {
    pub id: String,
    pub label: String,
    pub models: Vec<ModelInfo>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ModelInfo {
    pub id: String, // 全局唯一 model_id，如 "deepseek:deepseek-chat"
    pub label: String,
    /// 是否接受图片输入。前端据此决定输入框的图片按钮是否可用。
    pub vision: bool,
}

// ── 构造逻辑 ──────────────────────────────────────────────────────────────

impl ModelResolver {
    /// 从 providers.yaml 的配置构造运行时索引
    pub fn from_config(config: ProvidersConfig) -> Self {
        let mut models: HashMap<ModelId, ModelEntry> = HashMap::new();
        let mut provider_list: Vec<ProviderInfo> = Vec::new();
        let mut default_model_id = String::new();
        let mut embedding_model_id = String::new();

        for provider in &config.providers {
            let mut model_infos = Vec::new();
            for m in &provider.models {
                let model_id = format!("{}:{}", provider.id, m.id);
                model_infos.push(ModelInfo {
                    id: model_id.clone(),
                    label: m.label.clone(),
                    vision: m.vision,
                });
                models.insert(
                    model_id.clone(),
                    ModelEntry {
                        base_url: provider.base_url.clone(),
                        // 只在这里展开 `${ENV}`：`raw` 保持原样，落盘不会把占位符固化成明文。
                        api_key: resolve_env_vars(&provider.api_key),
                        api_model_name: m.id.clone(),
                        vision: m.vision,
                        provider_label: provider.label.clone(),
                        model_label: m.label.clone(),
                    },
                );
            }
            provider_list.push(ProviderInfo {
                id: provider.id.clone(),
                label: provider.label.clone(),
                models: model_infos,
            });

            // 第一个 provider 的第一个 model 作为系统默认
            if default_model_id.is_empty() && !provider.models.is_empty() {
                default_model_id = format!("{}:{}", provider.id, provider.models[0].id);
            }
            // 第一个标了 kind: embedding 的模型作为 embedding 模型
            if embedding_model_id.is_empty() {
                if let Some(em) = provider
                    .models
                    .iter()
                    .find(|m| m.kind.as_deref() == Some("embedding"))
                {
                    embedding_model_id = format!("{}:{}", provider.id, em.id);
                }
            }
        }

        // 没显式标 embedding 时，回落到默认模型（保持旧行为）
        if embedding_model_id.is_empty() {
            embedding_model_id = default_model_id.clone();
        }

        Self {
            models,
            default_model_id,
            embedding_model_id,
            provider_list,
            raw: config.providers,
        }
    }

    /// 原始配置（含 api_key），供设置页回填。
    pub fn providers_raw(&self) -> &[ProviderDef] {
        &self.raw
    }

    /// 根据 model_id 查找对应的 ModelEntry
    ///
    /// **`model_id` 必须是 `provider:model` 形态**（`from_config` 里就是这么拼的）。
    /// 传 `api_model_name`（不带 provider 前缀）会静默返回 `None` —— 两者都是
    /// `&str`，编译器分不出来，所以调用方务必用 `entry` 里那份而不是 `LlmClient.model`。
    pub fn resolve(&self, model_id: &str) -> Option<&ModelEntry> {
        self.models.get(model_id)
    }

    /// 按 **`api_model_name`**（发给 API 的那个裸名字）反查条目。
    ///
    /// 只在拿到 `LlmClient`、丢了 provider 前缀时用。条目数量是个位数，
    /// 线性扫无所谓。
    pub fn resolve_by_api_name(&self, api_model_name: &str) -> Option<&ModelEntry> {
        self.models
            .values()
            .find(|e| e.api_model_name == api_model_name)
    }
}

// ── 配置文件加载与落盘 ────────────────────────────────────────────────────

/// 内置默认模板。编译进二进制，不依赖安装包里的任何文件。
const DEFAULT_TEMPLATE: &str = include_str!("../assets/providers.default.yaml");

/// `providers.yaml` 在数据目录中的位置。
pub fn providers_path() -> PathBuf {
    data_dir().join("providers.yaml")
}

/// 加载配置；文件不存在或为空时先用内置模板展开一份。
///
/// 解析失败**不静默覆盖**：把原文件改名备份，再用模板重建，并记一条警告。
/// 返回值第二项是给前端提示的警告（无警告时为 `None`）。
pub fn load_or_init(path: &Path) -> (ProvidersConfig, Option<String>) {
    let mut warning = None;

    let text = match std::fs::read_to_string(path) {
        Ok(t) if !t.trim().is_empty() => t,
        Ok(_) => {
            // 0 字节 / 全空白：一定是上次写入被打断，按不存在处理。
            save_atomic(path, &DEFAULT_TEMPLATE.to_string())
                .unwrap_or_else(|e| panic!("写默认模型配置失败（{}）: {e}", path.display()));
            DEFAULT_TEMPLATE.to_string()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            save_atomic(path, &DEFAULT_TEMPLATE.to_string())
                .unwrap_or_else(|e| panic!("写默认模型配置失败（{}）: {e}", path.display()));
            DEFAULT_TEMPLATE.to_string()
        }
        Err(e) => panic!("读模型配置失败（{}）: {e}", path.display()),
    };

    // 解析原文，不预先展开 `${ENV}`：占位符留到构造 ModelEntry 时才替换，
    // 否则 raw 里只剩明文，设置页一保存就把占位符固化了。
    match serde_yaml::from_str::<ProvidersConfig>(&text) {
        Ok(cfg) if !cfg.providers.is_empty() => (cfg, warning),
        other => {
            // 语法错 / 空 providers：备份原文件后重建，绝不吞掉用户数据。
            let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
            let broken = path.with_extension(format!("yaml.broken-{stamp}"));
            let _ = std::fs::rename(path, &broken);

            let reason = match other {
                Ok(_) => "providers 为空".to_string(),
                Err(e) => format!("YAML 解析失败: {e}"),
            };
            warning = Some(format!(
                "模型配置{}，已备份为 {} 并重建默认配置，请重新填写 api key",
                reason,
                broken.display()
            ));

            save_atomic(path, &DEFAULT_TEMPLATE.to_string())
                .unwrap_or_else(|e| panic!("重建模型配置失败（{}）: {e}", path.display()));
            let cfg = serde_yaml::from_str::<ProvidersConfig>(DEFAULT_TEMPLATE)
                .expect("内置模型配置模板自身不合法");
            (cfg, warning)
        }
    }
}

/// 原子写入：先写 `.tmp`，再 rename 覆盖。
///
/// 直接覆写的话，写到一半断电就会留下一个坏文件 —— 而那是启动即崩的故障。
/// 写入的 `text` 是调用方给的原始内容（`${ENV}` 占位符原样保留，不会被展开成明文）。
pub fn save_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("yaml.tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// 把配置对象序列化成 yaml 并落盘。
pub fn save_config(path: &Path, cfg: &ProvidersConfig) -> Result<(), String> {
    let text = serde_yaml::to_string(cfg).map_err(|e| format!("序列化失败: {e}"))?;
    save_atomic(path, &text).map_err(|e| format!("写入失败（{}）: {e}", path.display()))
}

/// 把 `${VAR_NAME}` 占位符替换为环境变量的值；变量不存在时原样保留。
pub fn resolve_env_vars(text: &str) -> String {
    let re = regex::Regex::new(r"\$\{(\w+)\}").unwrap();
    re.replace_all(text, |caps: &regex::Captures| {
        std::env::var(&caps[1]).unwrap_or_else(|_| caps[0].to_string())
    })
    .to_string()
}

/// 校验前端提交的配置。返回中文错误信息，前端可直接展示。
pub fn validate(cfg: &ProvidersConfig) -> Result<(), String> {
    if cfg.providers.is_empty() {
        return Err("至少需要一个提供商".to_string());
    }

    let id_re = regex::Regex::new(r"^[a-z0-9][a-z0-9-]*$").unwrap();
    let mut seen_providers = std::collections::HashSet::new();

    for p in &cfg.providers {
        if !id_re.is_match(&p.id) {
            return Err(format!(
                "提供商标识 `{}` 非法：只能是小写字母、数字、连字符，且以字母或数字开头",
                p.id
            ));
        }
        if !seen_providers.insert(&p.id) {
            return Err(format!("提供商标识 `{}` 重复", p.id));
        }
        if !(p.base_url.starts_with("http://") || p.base_url.starts_with("https://")) {
            return Err(format!(
                "提供商 `{}` 的 base_url 必须以 http:// 或 https:// 开头",
                p.id
            ));
        }
        if p.models.is_empty() {
            return Err(format!("提供商 `{}` 下至少需要一个模型", p.id));
        }

        let mut seen_models = std::collections::HashSet::new();
        for m in &p.models {
            if m.id.trim().is_empty() {
                return Err(format!("提供商 `{}` 下存在模型标识为空的项", p.id));
            }
            if !seen_models.insert(&m.id) {
                return Err(format!("提供商 `{}` 下的模型 `{}` 重复", p.id, m.id));
            }
        }
    }

    Ok(())
}

// ── 运行时配置（config.yaml）──────────────────────────────────────────────
//
// 这是「用户的数据目录里那份 config.yaml」对应的类型与加载逻辑。
// 与 providers.yaml 同一套路：不存在就用内置模板展开，启动时读一次。
//
// 优先级设计（本项目的约定）：config.yaml 是**唯一**配置源，
// 不使用环境变量（除 `DATA_DIR_ENV` 用于定位数据目录本身）。
// 这层必须存在：config.yaml 也得知道放在哪个目录，而数据目录只能靠它定位。

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct RuntimeConfig {
    /// 监听地址。默认 127.0.0.1。
    pub host: String,
    /// 监听端口。默认 2663。
    pub port: u16,
    /// 外部插件接入鉴权令牌。空 = 插件接入禁用。
    pub plugin_register_token: String,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 2663,
            plugin_register_token: String::new(),
        }
    }
}

/// `config.yaml` 在数据目录中的位置。
pub fn config_path() -> PathBuf {
    data_dir().join("config.yaml")
}

/// 加载运行时配置。文件不存在 / 为空时先用内置模板展开一份。
///
/// 解析失败**不静默覆盖**：把原文件改名备份，再用模板重建，并记一条警告。
/// 返回值第二项是给前端/日志的警告（无警告时为 `None`）。
pub fn load_or_init_runtime(path: &Path) -> (RuntimeConfig, Option<String>) {
    let mut warning = None;

    let text = match std::fs::read_to_string(path) {
        Ok(t) if !t.trim().is_empty() => t,
        Ok(_) => {
            save_atomic(path, &DEFAULT_RUNTIME_TEMPLATE.to_string())
                .unwrap_or_else(|e| panic!("写默认运行时配置失败（{}）: {e}", path.display()));
            DEFAULT_RUNTIME_TEMPLATE.to_string()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            save_atomic(path, &DEFAULT_RUNTIME_TEMPLATE.to_string())
                .unwrap_or_else(|e| panic!("写默认运行时配置失败（{}）: {e}", path.display()));
            DEFAULT_RUNTIME_TEMPLATE.to_string()
        }
        Err(e) => panic!("读运行时配置失败（{}）: {e}", path.display()),
    };

    match serde_yaml::from_str::<RuntimeConfig>(&text) {
        Ok(cfg) => (cfg, warning),
        Err(e) => {
            // 语法错：备份原文件后重建，绝不吞掉用户数据。
            let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
            let broken = path.with_extension(format!("yaml.broken-{stamp}"));
            let _ = std::fs::rename(path, &broken);

            warning = Some(format!(
                "运行时配置解析失败（{e}），已备份为 {} 并重建默认配置",
                broken.display()
            ));

            save_atomic(path, &DEFAULT_RUNTIME_TEMPLATE.to_string())
                .unwrap_or_else(|e| panic!("重建运行时配置失败（{}）: {e}", path.display()));
            (RuntimeConfig::default(), warning)
        }
    }
}

/// 内置默认模板。编译进二进制，不依赖安装包里的任何文件。
const DEFAULT_RUNTIME_TEMPLATE: &str = include_str!("../assets/config.default.yaml");

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> ProvidersConfig {
        ProvidersConfig {
            providers: vec![ProviderDef {
                id: "deepseek".into(),
                label: "DeepSeek".into(),
                base_url: "https://x".into(),
                api_key: "k".into(),
                models: vec![
                    ModelDef {
                        id: "deepseek-v4-flash".into(),
                        label: "Flash".into(),
                        kind: None,
                        vision: true,
                    },
                    ModelDef {
                        id: "deepseek-v4-pro".into(),
                        label: "Pro".into(),
                        kind: None,
                        vision: false,
                    },
                ],
            }],
        }
    }

    /// `resolve` 的 key 带 provider 前缀，`LlmClient.model` 不带。
    ///
    /// 这条钉住两者的区别：`vision()` 曾经拿 `LlmClient.model` 去喂 `resolve`，
    /// 于是**永远查不到、永远返回 false**，配置里开着 `vision: true` 毫无作用。
    /// 两个参数都是 `&str`，编译器不会提示，只能靠测试守。
    #[test]
    fn resolver_keys_differ_from_api_names() {
        let r = ModelResolver::from_config(cfg());

        // 带前缀 → 查得到
        let e = r.resolve("deepseek:deepseek-v4-flash").expect("按 model_id 应能查到");
        assert!(e.vision);

        // 裸名 → resolve 查不到（这正是当初的 bug 形态）
        assert!(
            r.resolve("deepseek-v4-flash").is_none(),
            "resolve 用的是 `provider:model`，裸名查不到才符合预期"
        );

        // 裸名必须走 resolve_by_api_name
        let e = r
            .resolve_by_api_name("deepseek-v4-flash")
            .expect("按 api_model_name 应能查到");
        assert!(e.vision, "这就是 env::vision() 该走的路径");
    }

    /// 同一 provider 里有 vision 与非 vision 两种模型时不能串。
    #[test]
    fn resolve_by_api_name_does_not_mix_models() {
        let r = ModelResolver::from_config(cfg());
        assert!(!r.resolve_by_api_name("deepseek-v4-pro").unwrap().vision);
        assert!(r.resolve_by_api_name("deepseek-v4-flash").unwrap().vision);
        assert!(r.resolve_by_api_name("不存在的模型").is_none());
    }
}
