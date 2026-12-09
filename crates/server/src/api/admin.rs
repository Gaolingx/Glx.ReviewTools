use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;

use crate::auth;
use crate::db::STORE_DIR_NAME;
use crate::delivery;
use crate::discovery;
use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::snapshot;
use crate::state::AppState;
use crate::util;

#[derive(Debug, Deserialize, Default)]
pub struct TokenQuery {
    pub token: Option<String>,
}

fn check_admin(state: &AppState, headers: &HeaderMap, query: &TokenQuery) -> ApiResult<()> {
    auth::require_admin(state, headers, query.token.as_deref())
}

pub fn workspace_info(state: &AppState) -> Option<WorkspaceInfo> {
    state.try_with_db(|db| {
        let project_count: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM projects", [], |row| row.get(0))?;
        Ok(WorkspaceInfo {
            path: db.root.to_string_lossy().to_string(),
            name: db
                .root
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| db.root.to_string_lossy().to_string()),
            store_path: db.store.to_string_lossy().to_string(),
            project_count,
            free_bytes: db.free_bytes(),
        })
    })
}

pub async fn status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<ServerStatus>> {
    check_admin(&state, &headers, &query)?;
    let pairing = state.ensure_pairing();
    let lan_urls = state.lan_urls();
    Ok(Json(ServerStatus {
        server_id: state.server_id.clone(),
        host_name: state.host_name.clone(),
        port: state.port,
        review_url: lan_urls.first().map(|url| format!("{url}/review")),
        lan_urls,
        workspace: workspace_info(&state),
        pairing: Some(PairingInfo {
            code: pairing.code,
            expires_at: pairing.expires_at.to_rfc3339(),
            urls: state
                .lan_urls()
                .into_iter()
                .map(|url| format!("{url}/review"))
                .collect(),
        }),
    }))
}

// ---------- 工作区与目录浏览 ----------

pub async fn set_workspace(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(body): Json<SetWorkspaceRequest>,
) -> ApiResult<Json<WorkspaceInfo>> {
    check_admin(&state, &headers, &query)?;
    let path = PathBuf::from(body.path.trim());
    if !path.is_dir() {
        return Err(ApiError::BadRequest(format!(
            "这个位置不是一个可用的文件夹：{}",
            path.display()
        )));
    }
    let probe = path.join(STORE_DIR_NAME);
    if let Err(err) = std::fs::create_dir_all(&probe) {
        return Err(ApiError::BadRequest(format!(
            "无法在该文件夹中保存数据（需要写入权限）：{err}"
        )));
    }
    let _ = std::fs::remove_dir(&probe);
    state.open_workspace(&path)?;
    workspace_info(&state)
        .map(Json)
        .ok_or_else(|| ApiError::Internal("工作区打开失败".into()))
}

pub async fn fs_roots(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Vec<FsEntry>>> {
    check_admin(&state, &headers, &query)?;
    let mut entries: Vec<FsEntry> = Vec::new();
    #[cfg(target_os = "windows")]
    {
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            let path = PathBuf::from(&root);
            if path.is_dir() {
                entries.push(FsEntry {
                    name: format!("本地磁盘 {}", letter as char),
                    path: root,
                    is_dir: true,
                    size: 0,
                    kind: None,
                });
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        entries.push(FsEntry {
            name: "电脑".into(),
            path: "/".into(),
            is_dir: true,
            size: 0,
            kind: None,
        });
    }
    if let Some(home) = home_dir() {
        for (label, sub) in [
            ("桌面", "Desktop"),
            ("文档", "Documents"),
            ("下载", "Downloads"),
        ] {
            let candidate = home.join(sub);
            if candidate.is_dir() {
                entries.push(FsEntry {
                    name: label.into(),
                    path: candidate.to_string_lossy().to_string(),
                    is_dir: true,
                    size: 0,
                    kind: None,
                });
            }
        }
        entries.push(FsEntry {
            name: "个人文件夹".into(),
            path: home.to_string_lossy().to_string(),
            is_dir: true,
            size: 0,
            kind: None,
        });
    }
    Ok(Json(entries))
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .ok()
}

#[derive(Debug, Deserialize)]
pub struct FsListQuery {
    pub path: Option<String>,
    pub token: Option<String>,
}

pub async fn fs_list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<FsListQuery>,
) -> ApiResult<Json<FsListing>> {
    auth::require_admin(&state, &headers, query.token.as_deref())?;
    let path = match query
        .path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(path) => PathBuf::from(path),
        None => home_dir().unwrap_or_else(|| PathBuf::from(".")),
    };
    if !path.is_dir() {
        return Err(ApiError::BadRequest(format!(
            "文件夹不存在：{}",
            path.display()
        )));
    }
    let mut entries: Vec<FsEntry> = Vec::new();
    for entry in std::fs::read_dir(&path)? {
        let entry = entry?;
        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == STORE_DIR_NAME {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let kind = if is_dir {
            None
        } else {
            Some(util::classify(&entry_path).1.as_str().to_string())
        };
        entries.push(FsEntry {
            name,
            path: entry_path.to_string_lossy().to_string(),
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            kind,
        });
    }
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    Ok(Json(FsListing {
        parent: path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .filter(|p| !p.is_empty()),
        path: path.to_string_lossy().to_string(),
        entries,
    }))
}

// ---------- 项目 ----------

fn sanitize_segment(input: &str) -> String {
    let cleaned: String = input
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    cleaned.trim().trim_matches('.').to_string()
}

fn project_folder_name(date: &str, brand: &str, name: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for part in [date, brand, name] {
        let segment = sanitize_segment(part);
        if !segment.is_empty() {
            parts.push(segment);
        }
    }
    if parts.is_empty() {
        "未命名项目".to_string()
    } else {
        parts.join("_")
    }
}

#[derive(Debug, Deserialize)]
pub struct ProjectPreviewRequest {
    pub project_date: String,
    pub brand: String,
    pub name: String,
}

pub async fn preview_project(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(body): Json<ProjectPreviewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    check_admin(&state, &headers, &query)?;
    if sanitize_segment(&body.name).is_empty() {
        return Err(ApiError::BadRequest("请填写项目名称。".into()));
    }
    state.with_db(|db| {
        let folder = db.root.join(project_folder_name(
            &body.project_date,
            &body.brand,
            &body.name,
        ));
        let folder_str = folder.to_string_lossy().to_string();
        let existing = db.find_project_by_folder(&folder_str)?;
        Ok(Json(serde_json::json!({
            "folder_path": folder_str,
            "exists": folder.exists(),
            "existing_project": existing,
        })))
    })
}

pub async fn create_project(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(body): Json<CreateProjectRequest>,
) -> ApiResult<Json<Project>> {
    check_admin(&state, &headers, &query)?;
    if sanitize_segment(&body.name).is_empty() {
        return Err(ApiError::BadRequest("请填写项目名称。".into()));
    }
    let on_conflict = body.on_conflict.as_deref().unwrap_or("fail");
    let project = state.with_db(|db| {
        let folder = db.root.join(project_folder_name(
            &body.project_date,
            &body.brand,
            &body.name,
        ));
        let folder_str = folder.to_string_lossy().to_string();
        if folder.exists() {
            let existing = db.find_project_by_folder(&folder_str)?;
            if on_conflict == "use_existing" {
                return match existing {
                    Some(project) => Ok(project),
                    None => {
                        db.insert_project(&body.name, &body.brand, &body.project_date, &folder_str)
                    }
                };
            }
            return Err(ApiError::ConflictDetail(
                format!("已经有一个同名文件夹：{}", folder.display()),
                serde_json::json!({
                    "folder_path": folder_str,
                    "existing_project": existing,
                }),
            ));
        }
        std::fs::create_dir_all(&folder).map_err(|e| {
            ApiError::Internal(format!("无法创建项目文件夹 {}：{e}", folder.display()))
        })?;
        db.insert_project(&body.name, &body.brand, &body.project_date, &folder_str)
    })?;
    state.emit(
        "project.updated",
        serde_json::json!({ "project": project }),
        None,
    );
    Ok(Json(project))
}

pub async fn adopt_project(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(body): Json<AdoptProjectRequest>,
) -> ApiResult<Json<Project>> {
    check_admin(&state, &headers, &query)?;
    let folder = PathBuf::from(body.folder_path.trim());
    if !folder.is_dir() {
        return Err(ApiError::BadRequest(format!(
            "找不到这个文件夹：{}",
            folder.display()
        )));
    }
    let project = state.with_db(|db| {
        let folder_str = folder.to_string_lossy().to_string();
        if let Some(existing) = db.find_project_by_folder(&folder_str)? {
            return Ok(existing);
        }
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "项目".into());
        let mut parts = name.splitn(3, '_');
        let first = parts.next().unwrap_or_default().to_string();
        let (date, brand, project_name) = if util::parse_iso(&format!("{first}T00:00:00Z"))
            .is_some()
            || first.chars().all(|c| c.is_ascii_digit() || c == '-')
        {
            (
                first,
                parts.next().unwrap_or_default().to_string(),
                parts.next().unwrap_or(&name).to_string(),
            )
        } else {
            (String::new(), String::new(), name.clone())
        };
        db.insert_project(&project_name, &brand, &date, &folder_str)
    })?;
    state.emit(
        "project.updated",
        serde_json::json!({ "project": project }),
        None,
    );
    Ok(Json(project))
}

pub async fn list_projects(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Vec<Project>>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(state.with_db(|db| db.list_projects())?))
}

pub async fn get_project(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Project>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(state.with_db(|db| db.get_project(&id))?))
}

pub async fn list_versions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Vec<VersionSummary>>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(state.with_db(|db| {
        db.get_project(&id)?;
        db.list_versions(&id)
    })?))
}

// ---------- 提交审核 ----------

pub async fn preview_version(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<CreateVersionRequest>,
) -> ApiResult<Json<VersionPlan>> {
    check_admin(&state, &headers, &query)?;
    let free = state.with_db(|db| {
        db.get_project(&id)?;
        Ok(db.free_bytes())
    })?;
    let plan = snapshot::plan_version(&body.items, free)?;
    Ok(Json(plan))
}

pub async fn create_version(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(project_id): AxumPath<String>,
    Json(body): Json<CreateVersionRequest>,
) -> ApiResult<Json<VersionDetail>> {
    check_admin(&state, &headers, &query)?;

    if body.reviewer_device_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "请至少选择一台已连接的审核设备，再提交审核。".into(),
        ));
    }
    for device_id in &body.reviewer_device_ids {
        let device = state.with_db(|db| db.get_device(device_id))?;
        if device.kind != "reviewer" {
            return Err(ApiError::BadRequest(format!(
                "{} 不是审核设备，无法接收审核任务。",
                device.name
            )));
        }
        if device.status != "authorized" {
            return Err(ApiError::BadRequest(format!(
                "{} 还没有完成授权，无法接收审核任务。",
                device.name
            )));
        }
    }

    let (version_id, snapshot_dir, plan) = state.with_db(|db| {
        let project = db.get_project(&project_id)?;
        let free = db.free_bytes();
        let plan = snapshot::plan_version(&body.items, free)?;
        if plan.total_bytes + 64 * 1024 * 1024 > free {
            return Err(ApiError::BadRequest(format!(
                "工作区剩余空间不足（需要 {}，可用 {}）。请清理磁盘或换一个工作区。",
                util::human_bytes(plan.total_bytes),
                util::human_bytes(free)
            )));
        }
        let version_no = db.next_version_no(&project_id)?;
        let version_id = uuid::Uuid::new_v4().to_string();
        let label = format!("V{version_no:02}");
        db.conn.execute(
            "INSERT INTO versions (id, project_id, version_no, label, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![version_id, project_id, version_no, label, body.note, util::now_iso()],
        )?;
        let snapshot_dir = db.snapshot_dir(&project.id, &version_id);
        Ok((version_id, snapshot_dir, plan))
    })?;

    let mut copied: Vec<(String, String, i64, String, String, String, String)> = Vec::new();
    let copy_result: ApiResult<()> = async {
        for file in &plan.files {
            let rel = util::safe_rel_path(&file.rel_path).ok_or_else(|| {
                ApiError::BadRequest(format!("文件路径不安全：{}", file.rel_path))
            })?;
            let dst = snapshot_dir.join(&rel);
            let (size, sha) =
                snapshot::copy_to_snapshot(Path::new(&file.source_path), &dst).await?;
            let storage_path = dst.to_string_lossy().to_string();
            copied.push((
                file.rel_path.clone(),
                file.name.clone(),
                size as i64,
                sha,
                storage_path,
                file.mime.clone(),
                file.kind.clone(),
            ));
        }
        Ok(())
    }
    .await;

    if let Err(err) = copy_result {
        let _ = std::fs::remove_dir_all(&snapshot_dir);
        let _ = state.with_db(|db| {
            db.conn.execute(
                "DELETE FROM versions WHERE id = ?1",
                rusqlite::params![version_id],
            )?;
            Ok(())
        });
        return Err(err);
    }

    let assigned = body.reviewer_device_ids.clone();
    state.with_db(|db| {
        for (rel_path, name, size, sha256, storage_path, mime, kind) in &copied {
            db.conn.execute(
                "INSERT INTO version_files (id, version_id, rel_path, name, mime, kind, size, sha256, storage_path)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    version_id,
                    rel_path,
                    name,
                    mime,
                    kind,
                    size,
                    sha256,
                    storage_path
                ],
            )?;
        }
        db.assign_devices(&version_id, &assigned)?;
        Ok(())
    })?;

    let detail = state.with_db(|db| build_version_detail(db, &version_id))?;
    state.emit(
        "version.created",
        serde_json::json!({ "version": detail.version }),
        Some(assigned),
    );
    Ok(Json(detail))
}

pub fn build_version_detail(
    db: &crate::db::WorkspaceDb,
    version_id: &str,
) -> ApiResult<VersionDetail> {
    let version = db.get_version_summary(version_id)?;
    let project = db.get_project(&version.project_id)?;
    let files = db.list_version_files(version_id)?;
    let comments = db.list_comments(version_id)?;
    let siblings = db.list_versions(&version.project_id)?;
    Ok(VersionDetail {
        version,
        project,
        files,
        comments,
        siblings,
    })
}

pub async fn get_version(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<VersionDetail>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(state.with_db(|db| build_version_detail(db, &id))?))
}

pub async fn add_creator_comment(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(file_id): AxumPath<String>,
    Json(body): Json<CommentRequest>,
) -> ApiResult<Json<Comment>> {
    check_admin(&state, &headers, &query)?;
    let text = body.body.trim();
    if text.is_empty() {
        return Err(ApiError::BadRequest("评论内容不能为空。".into()));
    }
    let comment = state.with_db(|db| {
        let file = db.get_file(&file_id)?;
        db.insert_comment(
            &file.version_id,
            &file_id,
            None,
            &state.host_name,
            "creator",
            text,
            body.timecode_ms,
        )
    })?;
    let devices = state.with_db(|db| db.assigned_device_ids(&comment.version_id))?;
    state.emit(
        "comment.created",
        serde_json::json!({ "comment": comment }),
        Some(devices),
    );
    Ok(Json(comment))
}

// ---------- 设备 ----------

fn with_online(state: &AppState, mut device: Device) -> Device {
    device.online = state.is_device_online(&device);
    device
}

pub async fn list_devices(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Vec<Device>>> {
    check_admin(&state, &headers, &query)?;
    let devices = state.with_db(|db| db.list_devices())?;
    Ok(Json(
        devices
            .into_iter()
            .map(|d| with_online(&state, d))
            .collect(),
    ))
}

pub async fn reset_pairing_code(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<PairingInfo>> {
    check_admin(&state, &headers, &query)?;
    let pairing = state.reset_pairing();
    Ok(Json(PairingInfo {
        code: pairing.code,
        expires_at: pairing.expires_at.to_rfc3339(),
        urls: state
            .lan_urls()
            .into_iter()
            .map(|url| format!("{url}/review"))
            .collect(),
    }))
}

pub async fn update_device(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<UpdateDeviceRequest>,
) -> ApiResult<Json<Device>> {
    check_admin(&state, &headers, &query)?;
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let device = state.with_db(|db| db.update_device(&id, name, body.can_download))?;
    let device = with_online(&state, device);
    state.emit(
        "device.updated",
        serde_json::json!({ "device": device }),
        Some(vec![id.clone()]),
    );
    Ok(Json(device))
}

pub async fn authorize_device(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Device>> {
    check_admin(&state, &headers, &query)?;
    let device = state.with_db(|db| {
        let device = db.get_device(&id)?;
        if device.kind != "reviewer" {
            return Err(ApiError::BadRequest("只有审核设备需要授权。".into()));
        }
        db.set_device_status(&id, "authorized")?;
        db.get_device(&id)
    })?;
    let device = with_online(&state, device);
    state.emit(
        "device.updated",
        serde_json::json!({ "device": device }),
        Some(vec![id.clone()]),
    );
    Ok(Json(device))
}

pub async fn revoke_device(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Device>> {
    check_admin(&state, &headers, &query)?;
    let device = state.with_db(|db| {
        db.get_device(&id)?;
        db.set_device_status(&id, "revoked")?;
        db.get_device(&id)
    })?;
    let device = with_online(&state, device);
    state.emit(
        "device.updated",
        serde_json::json!({ "device": device }),
        Some(vec![id.clone()]),
    );
    Ok(Json(device))
}

pub async fn discover_receivers(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Vec<DiscoveredReceiver>>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(
        discovery::scan_receivers(std::time::Duration::from_millis(1500)).await,
    ))
}

pub async fn connect_receiver(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(body): Json<ConnectReceiverRequest>,
) -> ApiResult<Json<Device>> {
    check_admin(&state, &headers, &query)?;
    let base = format!("http://{}:{}", body.host.trim(), body.port);
    let request_id = uuid::Uuid::new_v4().to_string();
    let creator_name = body
        .creator_name
        .clone()
        .unwrap_or_else(|| state.host_name.clone());

    let response = state
        .http
        .post(format!("{base}/v1/pair/request"))
        .json(&serde_json::json!({
            "request_id": request_id,
            "creator_name": creator_name,
            "server_id": state.server_id,
        }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| {
            ApiError::BadRequest(format!(
                "无法连接到 {base}，请确认接收电脑上的程序已启动并且两台设备在同一局域网。({e})"
            ))
        })?;
    if !response.status().is_success() {
        return Err(ApiError::BadRequest(format!(
            "接收电脑拒绝了连接请求（{}）。",
            response.status()
        )));
    }

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        if tokio::time::Instant::now() > deadline {
            return Err(ApiError::BadRequest(
                "等待接收电脑确认超时。请在接收电脑上点击“允许连接”后重试。".into(),
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
        let response = state
            .http
            .get(format!("{base}/v1/pair/status?request_id={request_id}"))
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| ApiError::BadRequest(format!("与接收电脑的连接中断：{e}")))?;
        let status_body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ApiError::Internal(format!("接收电脑返回了无法识别的数据：{e}")))?;
        match status_body.get("status").and_then(|v| v.as_str()) {
            Some("pending") | None => continue,
            Some("denied") => {
                return Err(ApiError::BadRequest("接收电脑拒绝了这次连接请求。".into()))
            }
            Some("approved") => {
                let token = status_body
                    .get("token")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| ApiError::Internal("接收电脑没有返回配对令牌。".into()))?;
                let name = status_body
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("接收电脑")
                    .to_string();
                let receive_root = status_body
                    .get("receive_root")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let token_hash = util::sha256_hex(token.as_bytes());
                let device = state.with_db(|db| {
                    let device = db.insert_device(
                        &name,
                        "receiver",
                        "电脑",
                        "authorized",
                        Some(&token_hash),
                        Some(body.host.trim()),
                        Some(body.port as i64),
                    )?;
                    db.set_device_pair_token(&device.id, token)?;
                    if let Some(root) = receive_root.as_deref() {
                        db.set_device_endpoint(
                            &device.id,
                            body.host.trim(),
                            body.port as i64,
                            Some(root),
                        )?;
                    }
                    db.get_device(&device.id)
                })?;
                let device = with_online(&state, device);
                state.emit(
                    "device.updated",
                    serde_json::json!({ "device": device }),
                    None,
                );
                return Ok(Json(device));
            }
            Some(other) => {
                return Err(ApiError::Internal(format!(
                    "接收电脑返回了未知状态：{other}"
                )))
            }
        }
    }
}

pub async fn ping_receiver(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<serde_json::Value>> {
    check_admin(&state, &headers, &query)?;
    let info = delivery::ping_receiver(&state, &id).await?;
    Ok(Json(info))
}

// ---------- 交付 ----------

pub async fn list_deliveries(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Vec<Delivery>>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(state.with_db(|db| db.list_deliveries(None))?))
}

pub async fn create_delivery(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(body): Json<CreateDeliveryRequest>,
) -> ApiResult<Json<Delivery>> {
    check_admin(&state, &headers, &query)?;

    let device = state.with_db(|db| db.get_device(&body.device_id))?;
    if device.kind != "receiver" {
        return Err(ApiError::BadRequest("请选择一台接收电脑。".into()));
    }
    if device.status != "authorized" {
        return Err(ApiError::BadRequest("这台接收电脑的授权已被取消。".into()));
    }

    let (status, files) = state.with_db(|db| {
        let version = db.get_version_summary(&body.version_id)?;
        let files = db.list_version_files(&body.version_id)?;
        Ok((version.status, files))
    })?;
    if status != "approved" {
        return Err(ApiError::BadRequest(
            "只有审核通过的版本才能正式交付。当前版本还没有全部通过审核。".into(),
        ));
    }
    if files.is_empty() {
        return Err(ApiError::BadRequest("这个版本没有可交付的文件。".into()));
    }

    delivery::ping_receiver(&state, &body.device_id).await?;

    let total_bytes: i64 = files.iter().map(|f| f.size).sum();
    let manifest: Vec<(String, String, i64, String)> = files
        .iter()
        .map(|f| (f.id.clone(), f.rel_path.clone(), f.size, f.sha256.clone()))
        .collect();
    let delivery_id = state.with_db(|db| {
        db.insert_delivery(&body.version_id, &body.device_id, total_bytes, &manifest)
    })?;

    let delivery = state.with_db(|db| db.get_delivery(&delivery_id))?;
    state.emit(
        "delivery.updated",
        serde_json::json!({ "delivery": delivery }),
        None,
    );

    let state_for_task = state.clone();
    let id_for_task = delivery_id.clone();
    tokio::spawn(async move {
        delivery::run_delivery(state_for_task, id_for_task).await;
    });

    Ok(Json(delivery))
}

pub async fn retry_delivery(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Delivery>> {
    check_admin(&state, &headers, &query)?;
    let delivery = state.with_db(|db| db.get_delivery(&id))?;
    if delivery.status == "completed" {
        return Err(ApiError::BadRequest(
            "这次交付已经成功完成，无需重试。".into(),
        ));
    }
    if state.active_deliveries.lock().unwrap().contains(&id) {
        return Err(ApiError::BadRequest("这次交付正在进行中。".into()));
    }
    let state_for_task = state.clone();
    let id_for_task = id.clone();
    tokio::spawn(async move {
        delivery::run_delivery(state_for_task, id_for_task).await;
    });
    Ok(Json(delivery))
}

pub async fn get_delivery(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Delivery>> {
    check_admin(&state, &headers, &query)?;
    Ok(Json(state.with_db(|db| db.get_delivery(&id))?))
}
