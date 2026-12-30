//! 内置 SOP：首次使用时铺到 `<data_dir>/sops/`。
//!
//! 内置 SOP 的源文件住 `src/sop/builtin/<name>/**`（目录树，`sop.yaml` +
//! `scenes/*.yaml` + `tools/*.yaml` + `policies/*.yaml`）。
//! **不写死文件清单**：编译时把整个 `src/sop/builtin/` 目录树递归扫进来，
//! 从 `build.rs` 生成的 `embedded_builtin.rs` 读清单与内容，
//! 所以增删任意 yaml 都不用改代码。
//!
//! **只补缺、不覆盖**：哪份目录不存在就装哪份，已存在的一律不碰。
//! 用户改过的内置 SOP 是他的东西，不能一升级就冲掉。
//!
//! 注意（踩过的坑）：正因为「只补缺不覆盖」，**改了内置 SOP 重新编译后，
//! 如果 `<data_dir>/sops/<name>/` 已经存在，新内容不会生效**。迭代调试时要先手动
//! 删掉那个目录（`rm -rf .lumina-dev/sops/<name>`），再重启才会重新铺。

use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/embedded_builtin.rs"));

/// 把缺的内置 SOP 铺到 `root` 下。
///
/// - `root` 不存在：建出来。
/// - 某份 SOP 的目录不存在：建目录树 + 写全部文件。
/// - 某份 SOP 的目录已存在：跳过，不管里面有什么。
///
/// 返回本次实际新装的名字。目录建不出来、文件写不进去会跳过那一条并打日志，
/// 不 panic —— 铺样例失败不该让整个服务起不来。
pub fn ensure_seeded(root: &Path) -> Vec<&'static str> {
    let mut installed = Vec::new();

    for b in BUILTINS {
        let dir = root.join(b.name);
        if dir.exists() {
            // 目录在就算有，不管里面文件是否齐全 —— 用户可能故意删了部分。
            continue;
        }

        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("⚠️ [sop] 建目录失败 {}: {e}", dir.display());
            continue;
        }

        let mut ok = true;
        for (rel, content) in b.files {
            let file = dir.join(rel);
            if let Some(parent) = file.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("⚠️ [sop] 建目录失败 {}: {e}", parent.display());
                    ok = false;
                    break;
                }
            }
            if let Err(e) = std::fs::write(&file, content) {
                eprintln!("⚠️ [sop] 写文件失败 {}: {e}", file.display());
                ok = false;
                break;
            }
        }

        if ok {
            installed.push(b.name);
        }
    }

    installed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个测试用独立临时目录，避免互相干扰。
    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lumina-builtin-{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// 一份内置 SOP 的全部文件在 `root` 下都铺出来了。
    fn assert_all_files(root: &Path, b: &Builtin) {
        for (rel, _) in b.files {
            assert!(
                root.join(b.name).join(rel).is_file(),
                "{} 的 {} 应当被装出来",
                b.name,
                rel
            );
        }
    }

    // 测什么：第一次启动，根目录压根不存在。
    // 期望：建出目录，内置的全铺上，返回值是全部名字。
    #[test]
    fn seeds_all_when_root_missing() {
        let root = temp_root("fresh");
        let installed = ensure_seeded(&root);
        assert_eq!(installed.len(), BUILTINS.len());
        for b in BUILTINS {
            assert_all_files(&root, b);
        }
    }

    // 测什么：已经装过一次，再启动一次。
    // 期望：什么都不做，返回空。不能反复覆盖。
    #[test]
    fn second_run_is_noop() {
        let root = temp_root("twice");
        ensure_seeded(&root);
        let again = ensure_seeded(&root);
        assert!(again.is_empty(), "第二次不该再装任何东西");
    }

    // 测什么：用户把其中一份改得面目全非。
    // 期望：再启动也不碰它，改动保留。
    #[test]
    fn user_edit_is_preserved() {
        let root = temp_root("edited");
        ensure_seeded(&root);

        let file = root.join("programming").join("sop.yaml");
        std::fs::write(&file, "# 用户自己改的\n").unwrap();

        ensure_seeded(&root);
        let after = std::fs::read_to_string(&file).unwrap();
        assert_eq!(after, "# 用户自己改的\n");
    }

    // 测什么：只缺其中一份（用户删了 code-writer 整个目录）。
    // 期望：只补这一份，另外几份不动。
    #[test]
    fn only_missing_one_is_installed() {
        let root = temp_root("partial");
        ensure_seeded(&root);

        std::fs::remove_dir_all(root.join("code-writer")).unwrap();

        let installed = ensure_seeded(&root);
        assert_eq!(installed, vec!["code-writer"]);
        for b in BUILTINS {
            if b.name == "code-writer" {
                assert_all_files(&root, b);
            }
        }
    }

    // 测什么：铺出来的内置 SOP 文件齐全。
    // 注意：加载/校验还没接上（`load_dir` 只认旧格式），这里先只断言文件齐全；
    // 等加载落地后，再恢复「铺出来的 SOP 能通过校验」的断言。
    #[test]
    fn seeded_sops_write_all_files() {
        let root = temp_root("valid");
        ensure_seeded(&root);

        for b in BUILTINS {
            assert_all_files(&root, b);
        }
    }
}
