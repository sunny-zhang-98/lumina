//! 通用小工具。

/// 取必填字符串：去空白，空 / 缺省就用 `err` 报错。
///
/// ```ignore
/// let name = require_str(body.name.as_deref(), "name 不能为空")?;
/// ```
pub fn require_str<'a>(v: Option<&'a str>, err: impl Into<String>) -> Result<&'a str, String> {
    v.map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err.into())
}

/// 取可选的去空白字符串：空 / 缺省返回 `None`。
pub fn trim_opt(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}
