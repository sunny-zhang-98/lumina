//! 命名约束 —— hub 与客户端**必须**用同一份规则。
//!
//! 这三条规则原本住在 hub 的 `tools` 模块里。协议 crate 抽出来的时候一起搬了过来，
//! 理由是它们**不是 hub 的策略，而是协议的语法**：插件作者写工具名时要照着它来，
//! 客户端在本地校验时也要照着它来，两边不一致的话，客户端会以为自己注册成功了，
//! 而 hub 回一个 `rejected`。
//!
//! hub 侧原来的路径（`crate::tools::is_valid_namespace` 等）保留为再导出，
//! 免得整个代码库都跟着改 import。

/// 命名空间（`fs`、`web`、插件 ID）必须为 `^[a-z0-9][a-z0-9-]*$`：禁 `.` 禁 `_`。
///
/// 禁令的**唯一理由**是保证内部名 `a.b` → API 名 `a_b` 的转换是单射的：
/// 命名空间里没有下划线，API 名里第一个下划线就必然是那个点号。
pub fn is_valid_namespace(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// 工具局部名与状态 `key` 共用同一条规则：`^[a-zA-Z0-9_-]+$`（禁点号）。
///
/// 点号是命名空间分隔符，因此局部名里不能有它。
pub fn is_valid_local_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// 分组路径（`tools[].group`）：`"文件.读取"` 这样按 `.` 分段，空串 = 未声明。
///
/// **故意不复用 `is_valid_namespace`**。那条规则禁大写、禁下划线、禁中文，因为它的
/// 产物会进标识符位置（要保证 API 名单射）。分组不进任何标识符位置 —— 它只被前端
/// 拿去渲染标题，所以中文和大写不但可以，正是想要的
/// （写 `"文件.读取"` 比 `"file.read"` 对使用面板的人有用得多）。
///
/// 这里只做**防爆**校验，不约束形状：每段去空白后非空、无控制字符、总长有上限。
/// 上限存在的理由是它会落进 `plugins` 表的 JSONB 并被前端渲染。
pub fn is_valid_group(s: &str) -> bool {
    /// 够长了 —— 分组是给标题用的，一个标题超过 64 字符已经不可能是想分组。
    const MAX_GROUP_LEN: usize = 64;

    if s.is_empty() {
        return true; // 未声明，合法
    }
    if s.chars().count() > MAX_GROUP_LEN {
        return false;
    }
    if s.chars().any(|c| c.is_control()) {
        return false;
    }
    // 每段非空：`"a..b"` / `"a."` / `".a"` 都会被这里挡掉
    s.split('.').all(|seg| !seg.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_rejects_underscore_dot_uppercase() {
        assert!(is_valid_namespace("editor"));
        assert!(is_valid_namespace("my-tools"));
        assert!(is_valid_namespace("k8s2"));
        // 禁下划线与点号（保证 API 名转换单射）
        assert!(!is_valid_namespace("my_tools"));
        assert!(!is_valid_namespace("my.tools"));
        assert!(!is_valid_namespace("Editor"));
        assert!(!is_valid_namespace("-editor"));
        assert!(!is_valid_namespace(""));
    }

    #[test]
    fn local_name_allows_underscore_but_not_dot() {
        assert!(is_valid_local_name("read_file"));
        assert!(is_valid_local_name("Read-File"));
        assert!(!is_valid_local_name("read.file"));
        assert!(!is_valid_local_name(""));
    }

    #[test]
    fn group_accepts_free_text_including_chinese() {
        // 空 = 未声明
        assert!(is_valid_group(""));
        // 中文、大写、下划线、连字符、空格都可以 —— 它不进标识符位置
        assert!(is_valid_group("文件"));
        assert!(is_valid_group("文件.读取"));
        assert!(is_valid_group("文本编辑.插入"));
        assert!(is_valid_group("File_IO.Read-Only"));
        assert!(is_valid_group("a.b.c"));
        // 段内允许空格（标题里就是想显示成词组）
        assert!(is_valid_group("文本 编辑.插入"));
    }

    #[test]
    fn group_rejects_empty_segments_and_junk() {
        // 空段：这些看着像分组、实际是打错了
        assert!(!is_valid_group("a..b"));
        assert!(!is_valid_group("a."));
        assert!(!is_valid_group(".a"));
        assert!(!is_valid_group("a. .b")); // 全空白的段
        assert!(!is_valid_group("."));
        // 控制字符
        assert!(!is_valid_group("a\nb"));
        assert!(!is_valid_group("a\u{7}b"));
        // 超长
        assert!(is_valid_group(&"字".repeat(64)));
        assert!(!is_valid_group(&"字".repeat(65)));
    }
}
