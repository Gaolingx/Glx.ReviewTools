//! 单元测试：覆盖端到端流程没有直接断言到的纯逻辑（文件分类、路径安全、版本清单、审核状态推导）。

use std::path::PathBuf;

use glx_review_server::db::WorkspaceDb;
use glx_review_server::models::VersionItemInput;
use glx_review_server::snapshot::plan_version;
use glx_review_server::util::{self, FileKind};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glx-review-unit-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn classify_covers_common_file_types() {
    let cases = [
        ("海报.PNG", FileKind::Image),
        ("宣传片.mp4", FileKind::Video),
        ("配乐.wav", FileKind::Audio),
        ("方案.pdf", FileKind::Pdf),
        ("文案.txt", FileKind::Text),
        ("数据.csv", FileKind::Text),
        ("页面.html", FileKind::Text),
        ("提案.pptx", FileKind::Office),
        ("素材.zip", FileKind::Archive),
        ("设计稿.psd", FileKind::Other),
    ];
    for (name, expected) in cases {
        let (mime, kind) = util::classify(std::path::Path::new(name));
        assert_eq!(kind, expected, "{name} 应当被识别为 {expected:?}");
        if name.ends_with(".html") {
            assert_eq!(mime, "text/plain; charset=utf-8", "HTML 必须按纯文本处理");
        }
    }
}

#[test]
fn previewable_kinds_are_limited_to_browser_native_types() {
    assert!(FileKind::Image.previewable());
    assert!(FileKind::Video.previewable());
    assert!(FileKind::Audio.previewable());
    assert!(FileKind::Pdf.previewable());
    assert!(FileKind::Text.previewable());
    assert!(!FileKind::Office.previewable());
    assert!(!FileKind::Archive.previewable());
    assert!(!FileKind::Other.previewable());
}

#[test]
fn safe_rel_path_rejects_traversal_and_absolute_paths() {
    assert_eq!(
        util::safe_rel_path("素材/细节图.jpg"),
        Some(PathBuf::from("素材").join("细节图.jpg"))
    );
    assert_eq!(
        util::safe_rel_path("素材\\细节图.jpg"),
        Some(PathBuf::from("素材").join("细节图.jpg"))
    );
    assert_eq!(util::safe_rel_path("../secret.txt"), None);
    assert_eq!(util::safe_rel_path("C:/Windows/system32"), None);
    assert_eq!(util::safe_rel_path("   "), None);
}

#[test]
fn human_bytes_is_readable() {
    assert_eq!(util::human_bytes(512), "512 B");
    assert_eq!(util::human_bytes(2048), "2.0 KB");
    assert_eq!(util::human_bytes(5 * 1024 * 1024), "5.0 MB");
}

#[test]
fn plan_version_expands_folders_and_keeps_relative_structure() {
    let root = temp_dir("plan");
    let assets = root.join("素材");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(root.join("文案.txt"), b"copy").unwrap();
    std::fs::write(assets.join("细节图.jpg"), b"image").unwrap();
    std::fs::write(root.join(".DS_Store"), b"junk").unwrap();
    std::fs::create_dir_all(root.join(".glx-review")).unwrap();
    std::fs::write(root.join(".glx-review").join("review.db"), b"db").unwrap();

    let plan = plan_version(
        &[VersionItemInput {
            path: root.to_string_lossy().to_string(),
            is_dir: true,
        }],
        10 * 1024 * 1024,
    )
    .unwrap();

    let names: Vec<String> = plan.files.iter().map(|f| f.rel_path.clone()).collect();
    assert!(names.iter().any(|n| n.ends_with("文案.txt")));
    assert!(names.iter().any(|n| n.ends_with("素材/细节图.jpg")));
    assert!(
        !names
            .iter()
            .any(|n| n.contains(".glx-review") || n.contains(".DS_Store")),
        "内部数据与系统文件不应进入版本：{names:?}"
    );
    assert_eq!(plan.file_count, plan.files.len());
    assert!(plan.total_bytes > 0);
}

#[test]
fn plan_version_deduplicates_identical_names() {
    let first = temp_dir("dup-a");
    let second = temp_dir("dup-b");
    std::fs::write(first.join("海报.png"), b"a").unwrap();
    std::fs::write(second.join("海报.png"), b"b").unwrap();

    let plan = plan_version(
        &[
            VersionItemInput {
                path: first.join("海报.png").to_string_lossy().to_string(),
                is_dir: false,
            },
            VersionItemInput {
                path: second.join("海报.png").to_string_lossy().to_string(),
                is_dir: false,
            },
        ],
        1024 * 1024,
    )
    .unwrap();

    let names: Vec<String> = plan.files.iter().map(|f| f.rel_path.clone()).collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"海报.png".to_string()));
    assert!(names.iter().any(|n| n.starts_with("海报 (2)")));
}

#[test]
fn plan_version_reports_missing_paths_and_empty_folders() {
    let missing = plan_version(
        &[VersionItemInput {
            path: "/definitely/not/here.txt".into(),
            is_dir: false,
        }],
        1024,
    );
    assert!(missing.is_err(), "不存在的路径必须报错而不是静默忽略");

    let empty = temp_dir("empty");
    let result = plan_version(
        &[VersionItemInput {
            path: empty.to_string_lossy().to_string(),
            is_dir: true,
        }],
        1024,
    );
    assert!(result.is_err(), "空文件夹必须给出明确提示");
}

#[test]
fn version_status_is_derived_from_per_file_decisions() {
    let workspace = temp_dir("status");
    let db = WorkspaceDb::open(&workspace).unwrap();
    let project = db
        .insert_project("项目", "品牌", "2026-12-08", "C:/tmp/项目")
        .unwrap();

    let version_id = uuid::Uuid::new_v4().to_string();
    db.conn
        .execute(
            "INSERT INTO versions (id, project_id, version_no, label, note, created_at) VALUES (?1, ?2, 1, 'V01', '', ?3)",
            rusqlite::params![version_id, project.id, util::now_iso()],
        )
        .unwrap();
    let file_a = uuid::Uuid::new_v4().to_string();
    let file_b = uuid::Uuid::new_v4().to_string();
    for (id, name) in [(file_a.clone(), "a.txt"), (file_b.clone(), "b.txt")] {
        db.conn
            .execute(
                "INSERT INTO version_files (id, version_id, rel_path, name, mime, kind, size, sha256, storage_path)
                 VALUES (?1, ?2, ?3, ?3, 'text/plain', 'text', 1, 'sha', 'C:/tmp')",
                rusqlite::params![id, version_id, name],
            )
            .unwrap();
    }

    let reviewer_one = db
        .insert_device(
            "手机",
            "reviewer",
            "iOS",
            "authorized",
            Some("h1"),
            None,
            None,
        )
        .unwrap();
    let reviewer_two = db
        .insert_device(
            "平板",
            "reviewer",
            "Android",
            "authorized",
            Some("h2"),
            None,
            None,
        )
        .unwrap();

    assert_eq!(db.compute_version_status(&version_id).unwrap(), "submitted");

    db.upsert_decision(&version_id, &file_a, &reviewer_one.id, "approved")
        .unwrap();
    db.upsert_decision(&version_id, &file_b, &reviewer_one.id, "approved")
        .unwrap();
    assert_eq!(db.compute_version_status(&version_id).unwrap(), "approved");

    // 只要有一台设备要求修改，整个版本就需要修改
    db.upsert_decision(&version_id, &file_a, &reviewer_two.id, "changes_requested")
        .unwrap();
    assert_eq!(
        db.compute_version_status(&version_id).unwrap(),
        "changes_requested"
    );
    assert_eq!(db.file_review_status(&file_a).unwrap(), "changes_requested");
    assert_eq!(db.file_review_status(&file_b).unwrap(), "approved");

    // 重新给出结论后状态随之更新
    db.upsert_decision(&version_id, &file_a, &reviewer_two.id, "approved")
        .unwrap();
    assert_eq!(db.compute_version_status(&version_id).unwrap(), "approved");

    let receiver = db
        .insert_device(
            "接收电脑",
            "receiver",
            "Windows",
            "authorized",
            None,
            None,
            None,
        )
        .unwrap();
    let mut ids = Vec::new();
    for status in ["preparing", "transferring", "completed", "failed"] {
        let id = db
            .insert_delivery(
                &version_id,
                &receiver.id,
                1,
                &[(file_a.clone(), "a.txt".into(), 1, "sha".into())],
            )
            .unwrap();
        db.set_delivery_status(&id, status, Some("原错误"), Some("原保存位置"))
            .unwrap();
        db.set_delivery_progress(&id, 1).unwrap();
        ids.push(id);
    }
    db.interrupt_deliveries().unwrap();
    for id in &ids[..2] {
        let delivery = db.get_delivery(id).unwrap();
        assert_eq!(delivery.status, "failed");
        assert!(delivery.error.unwrap().contains("继续传输"));
        assert_eq!(delivery.transferred_bytes, 1);
    }
    assert_eq!(db.get_delivery(&ids[2]).unwrap().status, "completed");
    assert_eq!(
        db.get_delivery(&ids[2]).unwrap().target_path.as_deref(),
        Some("原保存位置")
    );
    assert_eq!(
        db.get_delivery(&ids[3]).unwrap().error.as_deref(),
        Some("原错误")
    );
}
