//! 内置 SOP：首次使用时铺到 `~/.lumina/sops/`。
//!
//! 三份样例直接嵌进二进制（`include_str!`），部署时不用带额外目录。
//! 内容是「初始化数据」，改动频率低；要改就改 `builtin/*.yaml` 后重新编译。
//!
//! **只补缺、不覆盖**：哪份对应目录不存在就装哪份，已存在的一律不碰。
//! 用户改过的内置 SOP 是他的东西，不能一升级就冲掉。
//!
//! 注意（踩过的坑）：正因为「只补缺不覆盖」，**改了 `builtin/*.yaml` 重新编译后，
//! 如果 `~/.lumina/sops/<name>/` 已经存在，新内容不会生效**。迭代调试时要先手动
//! 删掉那个目录（`rm -rf ~/.lumina/sops/<name>`），再重启才会重新铺。

use std::path::Path;

/// 一份内置 SOP：目录名 + `sop.yaml` 原文。
struct Builtin {
    /// 目录名，同时也是 `sop.yaml` 里的 `name`。
    name: &'static str,
    /// `sop.yaml` 的内容。
    yaml: &'static str,
}

const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "onboarding",
        yaml: include_str!("builtin/onboarding.yaml"),
    },
    Builtin {
        name: "code-review",
        yaml: include_str!("builtin/code-review.yaml"),
    },
    Builtin {
        name: "daily-standup",
        yaml: include_str!("builtin/daily-standup.yaml"),
    },
    // 以下三份由数据库角色反推而来（角色 + 其 flow_steps/flow_connects 流程），
    // 目录名用英文 kebab-case，中文名放在 `title` 里 —— 因为校验要求
    // 「目录名 == spec.name」，中文目录名在 URL / SSH 传输上会很别扭。
    Builtin {
        name: "programming",
        yaml: include_str!("builtin/programming.yaml"),
    },
    Builtin {
        name: "code-writer",
        yaml: include_str!("builtin/code-writer.yaml"),
    },
    Builtin {
        name: "video-analyst",
        yaml: include_str!("builtin/video-analyst.yaml"),
    },
];

/// 内置 SOP 的名字清单，给需要遍历的地方用。
pub fn names() -> impl Iterator<Item = &'static str> {
    BUILTINS.iter().map(|b| b.name)
}

/// 把缺的内置 SOP 铺到 `root` 下。
///
/// - `root` 不存在：建出来。
/// - 某份 SOP 的目录不存在：建目录 + 写 `sop.yaml`。
/// - 某份 SOP 的目录已存在：跳过，不管里面有什么。
///
/// 返回本次实际新装的名字。目录建不出来、文件写不进去会跳过那一条并打日志，
/// 不 panic —— 铺样例失败不该让整个服务起不来。
pub fn ensure_seeded(root: &Path) -> Vec<&'static str> {
    let mut installed = Vec::new();

    for b in BUILTINS {
        let dir = root.join(b.name);
        if dir.exists() {
            // 目录在就算有，不管 `sop.yaml` 是否还在 —— 用户可能故意删了它。
            continue;
        }

        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("⚠️ [sop] 建目录失败 {}: {e}", dir.display());
            continue;
        }

        let file = dir.join("sop.yaml");
        if let Err(e) = std::fs::write(&file, b.yaml) {
            eprintln!("⚠️ [sop] 写文件失败 {}: {e}", file.display());
            continue;
        }

        installed.push(b.name);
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

    // 测什么：第一次启动，根目录压根不存在。
    // 期望：建出目录，内置的全铺上，返回值是全部名字。
    #[test]
    fn seeds_all_when_root_missing() {
        let root = temp_root("fresh");
        let installed = ensure_seeded(&root);
        assert_eq!(installed.len(), BUILTINS.len());
        for name in names() {
            assert!(
                root.join(name).join("sop.yaml").is_file(),
                "{name} 应当被装出来"
            );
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

        let file = root.join("onboarding").join("sop.yaml");
        std::fs::write(&file, "# 用户自己改的\n").unwrap();

        ensure_seeded(&root);
        let after = std::fs::read_to_string(&file).unwrap();
        assert_eq!(after, "# 用户自己改的\n");
    }

    // 测什么：只缺其中一份（用户删了 code-review 整个目录）。
    // 期望：只补这一份，另外两份不动。
    #[test]
    fn only_missing_one_is_installed() {
        let root = temp_root("partial");
        ensure_seeded(&root);

        std::fs::remove_dir_all(root.join("code-review")).unwrap();

        let installed = ensure_seeded(&root);
        assert_eq!(installed, vec!["code-review"]);
        assert!(root.join("code-review").join("sop.yaml").is_file());
    }

    // 测什么：铺出来的内置 SOP 能不能通过加载器校验。
    // 期望：全部 ok。内置的样例自己都跑不起来就没意义了。
    #[test]
    fn seeded_sops_pass_validation() {
        let root = temp_root("valid");
        ensure_seeded(&root);

        let report = crate::sop::load_dir(&root);
        assert_eq!(report.len(), BUILTINS.len());
        for entry in &report {
            assert!(
                entry.loaded().is_some(),
                "内置 SOP 应当能通过校验: {:?}",
                entry.failure()
            );
        }
    }
}
