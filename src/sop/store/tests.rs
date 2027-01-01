use super::*;
use uuid::Uuid;

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

fn tmp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("lumina-rename-{}", Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn seed(root: &Path) {
    write(
        root,
        "demo/sop.yaml",
        r#"apiVersion: 2
name: demo
prompt:
  layout: 你是助手
entry_scene: a
"#,
    );
    write(
        root,
        "demo/scenes/a.yaml",
        r#"apiVersion: 2
name: a
entry: 00000000-0000-0000-0000-000000000001
steps:
  - id: 00000000-0000-0000-0000-000000000001
    type: user_talk
    title: 开始
    next: []
"#,
    );
    write(
        root,
        "demo/scenes/b.yaml",
        r#"apiVersion: 2
name: b
extends:
  - a
entry: 00000000-0000-0000-0000-000000000002
steps:
  - id: 00000000-0000-0000-0000-000000000002
    type: user_talk
    title: 第二步
    next:
      - scene: a
"#,
    );
}

fn read_scene(root: &Path, name: &str) -> SceneSpec {
    let text = std::fs::read_to_string(
        root.join("demo").join("scenes").join(format!("{name}.yaml")),
    )
    .unwrap();
    serde_yaml::from_str(&text).unwrap()
}

#[test]
fn renames_plain_scene() {
    let root = tmp_root();
    seed(&root);
    rename_scene(&root, "demo", "b", "c").unwrap();
    assert!(root.join("demo/scenes/c.yaml").is_file());
    assert!(!root.join("demo/scenes/b.yaml").is_file());
    assert_eq!(read_scene(&root, "c").name, "c");
}

#[test]
fn renames_entry_and_updates_references() {
    let root = tmp_root();
    seed(&root);
    rename_scene(&root, "demo", "a", "x").unwrap();
    assert!(root.join("demo/scenes/x.yaml").is_file());
    assert!(!root.join("demo/scenes/a.yaml").is_file());

    let sop = read_spec(&root, "demo").unwrap();
    assert_eq!(sop.entry_scene, "x");

    let b = read_scene(&root, "b");
    assert_eq!(b.extends, vec!["x".to_string()]);
    assert_eq!(b.steps[0].next[0].scene.as_deref(), Some("x"));
}

#[test]
fn rejects_conflict_and_bad_names() {
    let root = tmp_root();
    seed(&root);
    assert!(matches!(
        rename_scene(&root, "demo", "b", "a"),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        rename_scene(&root, "demo", "b", ""),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        rename_scene(&root, "demo", "b", "a b"),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        rename_scene(&root, "demo", "zzz", "y"),
        Err(StoreError::NotFound(_))
    ));
    // 冲突时磁盘不变
    assert!(root.join("demo/scenes/b.yaml").is_file());
    assert!(root.join("demo/scenes/a.yaml").is_file());
}

#[test]
fn same_name_is_noop() {
    let root = tmp_root();
    seed(&root);
    rename_scene(&root, "demo", "a", "a").unwrap();
    assert!(root.join("demo/scenes/a.yaml").is_file());
}
