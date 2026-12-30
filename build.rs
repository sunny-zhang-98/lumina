//! 编译期扫描 `src/sop/builtin/`，生成 `embedded_builtin.rs`：
//! 把整棵目录树（每份 SOP 一个子目录）拍平成常量清单给 `src/sop/builtin.rs` 用。
//!
//! 这样内置 SOP 的文件清单**不写死在代码里** —— 在 `src/sop/builtin/` 下增删任何
//! 子目录 / yaml，重新编译即可，不用改 Rust 源码。
//!
//! 目录不存在或为空也是合法的（生成空清单，编译通过）。

use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let base = manifest_dir.join("src").join("sop").join("builtin");

    println!("cargo:rerun-if-changed=src/sop/builtin");

    let mut code = String::new();
    code.push_str("// 由 build.rs 生成，勿手改。\n");
    code.push_str("struct Builtin {\n");
    code.push_str("    name: &'static str,\n");
    code.push_str("    files: &'static [(&'static str, &'static str)],\n");
    code.push_str("}\n\n");

    code.push_str("const BUILTINS: &[Builtin] = &[\n");
    for name in subdirs(&base) {
        let dir = base.join(&name);
        let mut files: Vec<(String, String)> = Vec::new();
        collect(&dir, &dir, &mut files);
        files.sort_by(|a, b| a.0.cmp(&b.0));

        code.push_str(&format!("    Builtin {{\n        name: {:?},\n        files: &[\n", name));
        for (rel, abs) in files {
            let path = Path::new(&abs);
            println!("cargo:rerun-if-changed={}", path.display());
            code.push_str(&format!(
                "            ({:?}, include_str!({:?})),\n",
                rel,
                path.display().to_string()
            ));
        }
        code.push_str("        ],\n    },\n");
    }
    code.push_str("];\n");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("embedded_builtin.rs");
    std::fs::write(out, code).unwrap();
}

fn subdirs(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(s) = p.file_name().and_then(|s| s.to_str()) {
                out.push(s.to_string());
            }
        }
    }
    out.sort();
    out
}

/// 递归收集 `.yaml` / `.yml` 文件，`rel` 是相对 SOP 目录的 `/` 分隔路径。
fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, root, out);
        } else if matches!(
            p.extension().and_then(|s| s.to_str()),
            Some("yaml") | Some("yml")
        ) {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, p.display().to_string()));
        }
    }
}
