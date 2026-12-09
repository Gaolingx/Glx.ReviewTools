use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::state::*;

pub struct ReceiverError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl ReceiverError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        ReceiverError {
            status,
            code,
            message: message.into(),
        }
    }

    fn bad(message: impl Into<String>) -> Self {
        ReceiverError::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    fn not_found(message: impl Into<String>) -> Self {
        ReceiverError::new(StatusCode::NOT_FOUND, "not_found", message)
    }
}

impl IntoResponse for ReceiverError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({
                "error": { "code": self.code, "message": self.message }
            })),
        )
            .into_response()
    }
}

type Result<T> = std::result::Result<T, ReceiverError>;

fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn require_creator(state: &ReceiverState, headers: &HeaderMap) -> Result<PairedCreator> {
    let token = bearer(headers).ok_or_else(|| {
        ReceiverError::new(StatusCode::UNAUTHORIZED, "unauthorized", "缺少配对凭证。")
    })?;
    let hash = sha256_hex(token.as_bytes());
    state
        .creators
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.token_hash == hash)
        .cloned()
        .ok_or_else(|| {
            ReceiverError::new(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "配对凭证无效或已被接收端撤销，请重新连接。",
            )
        })
}

fn require_local(state: &ReceiverState, headers: &HeaderMap) -> Result<()> {
    let token = bearer(headers).ok_or_else(|| {
        ReceiverError::new(StatusCode::UNAUTHORIZED, "unauthorized", "缺少本机凭证。")
    })?;
    if token == state.config.lock().unwrap().admin_token {
        Ok(())
    } else {
        Err(ReceiverError::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "本机凭证无效。",
        ))
    }
}

// ---------- 配对 ----------

#[derive(Debug, Deserialize)]
pub struct PairRequestBody {
    pub request_id: String,
    pub creator_name: String,
    pub server_id: String,
}

pub async fn pair_request(
    State(state): State<Arc<ReceiverState>>,
    Json(body): Json<PairRequestBody>,
) -> Result<Json<serde_json::Value>> {
    if body.request_id.trim().is_empty() || body.server_id.trim().is_empty() {
        return Err(ReceiverError::bad("配对请求缺少必要信息。"));
    }
    let request = PairRequest {
        request_id: body.request_id.clone(),
        creator_name: body.creator_name.clone(),
        server_id: body.server_id.clone(),
        status: "pending".into(),
        created_at: now_iso(),
        token: None,
    };
    state
        .pair_requests
        .lock()
        .unwrap()
        .insert(body.request_id.clone(), request.clone());
    state.emit("pair.requested", serde_json::to_value(&request).unwrap());
    Ok(Json(json!({ "status": "pending" })))
}

pub async fn pair_status(
    State(state): State<Arc<ReceiverState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<serde_json::Value>> {
    let request_id = query
        .get("request_id")
        .ok_or_else(|| ReceiverError::bad("缺少 request_id。"))?;
    let requests = state.pair_requests.lock().unwrap();
    let request = requests
        .get(request_id)
        .ok_or_else(|| ReceiverError::not_found("没有这个配对请求，可能已经失效。"))?;
    let config = state.config.lock().unwrap().clone();
    Ok(Json(json!({
        "status": request.status,
        "token": request.token,
        "name": config.name,
        "device_id": config.device_id,
        "receive_root": config.receive_root,
    })))
}

// ---------- 状态 ----------

pub async fn ping(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>> {
    require_creator(&state, &headers)?;
    let config = state.config.lock().unwrap().clone();
    Ok(Json(json!({
        "device_id": config.device_id,
        "name": config.name,
        "receive_root": config.receive_root,
        "free_bytes": state.free_bytes(),
        "app_version": APP_VERSION,
    })))
}

// ---------- 交付 ----------

#[derive(Debug, Deserialize)]
pub struct BeginFile {
    pub file_id: String,
    pub rel_path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
pub struct BeginDelivery {
    pub delivery_id: String,
    pub project_name: String,
    pub version_label: String,
    pub total_bytes: u64,
    pub files: Vec<BeginFile>,
}

fn delivery_view(delivery: &DeliveryState) -> serde_json::Value {
    json!({
        "delivery_id": delivery.id,
        "status": delivery.status,
        "target_path": delivery.target_dir,
        "received_bytes": delivery.received_bytes,
        "files": delivery.files.iter().map(|f| json!({
            "file_id": f.file_id,
            "rel_path": f.rel_path,
            "size": f.size,
            "received_bytes": f.received,
            "status": f.status,
        })).collect::<Vec<_>>(),
    })
}

fn target_dir_for(state: &ReceiverState, body: &BeginDelivery) -> PathBuf {
    let root = state.receive_root();
    let project = sanitize_segment(&body.project_name);
    let version = sanitize_segment(&body.version_label);
    let base = root.join(&project).join(&version);
    let taken = |candidate: &PathBuf| {
        state
            .deliveries
            .lock()
            .unwrap()
            .values()
            .any(|d| std::path::Path::new(&d.target_dir) == candidate)
    };
    if !taken(&base) && !base.exists() {
        return base;
    }
    for index in 2..1000 {
        let next = root.join(&project).join(format!("{version} ({index})"));
        if !taken(&next) && !next.exists() {
            return next;
        }
    }
    base
}

pub async fn begin_delivery(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Json(body): Json<BeginDelivery>,
) -> Result<Json<serde_json::Value>> {
    let creator = require_creator(&state, &headers)?;
    if body.files.is_empty() {
        return Err(ReceiverError::bad("交付清单里没有文件。"));
    }
    if state
        .deliveries
        .lock()
        .unwrap()
        .contains_key(&body.delivery_id)
    {
        let deliveries = state.deliveries.lock().unwrap();
        let delivery = deliveries.get(&body.delivery_id).unwrap();
        return Ok(Json(delivery_view(delivery)));
    }

    let free = state.free_bytes();
    if body
        .total_bytes
        .checked_add(32 * 1024 * 1024)
        .is_none_or(|required| required > free)
    {
        return Err(ReceiverError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "insufficient_storage",
            format!(
                "接收电脑的磁盘空间不足：需要 {}，可用 {}。请在接收电脑上清理空间或换一个保存位置后重试。",
                human_bytes(body.total_bytes),
                human_bytes(free)
            ),
        ));
    }

    let target_dir = target_dir_for(&state, &body);
    std::fs::create_dir_all(&target_dir).map_err(|e| {
        ReceiverError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "storage_error",
            format!("无法创建保存文件夹 {}：{e}", target_dir.display()),
        )
    })?;

    let delivery = DeliveryState {
        id: body.delivery_id.clone(),
        project_name: body.project_name.clone(),
        version_label: body.version_label.clone(),
        creator_name: creator.creator_name.clone(),
        server_id: creator.server_id.clone(),
        target_dir: target_dir.to_string_lossy().to_string(),
        total_bytes: body.total_bytes,
        received_bytes: 0,
        status: "receiving".into(),
        error: None,
        created_at: now_iso(),
        finished_at: None,
        files: body
            .files
            .iter()
            .map(|f| FileState {
                file_id: f.file_id.clone(),
                rel_path: f.rel_path.clone(),
                size: f.size,
                sha256: f.sha256.clone(),
                received: 0,
                status: "pending".into(),
            })
            .collect(),
    };
    state
        .deliveries
        .lock()
        .unwrap()
        .insert(delivery.id.clone(), delivery.clone());
    state.persist_deliveries();
    state.emit("delivery.updated", delivery_view(&delivery));
    Ok(Json(delivery_view(&delivery)))
}

pub async fn delivery_status(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>> {
    require_creator(&state, &headers)?;
    let deliveries = state.deliveries.lock().unwrap();
    let delivery = deliveries
        .get(&id)
        .ok_or_else(|| ReceiverError::not_found("没有这次交付的记录。"))?;
    Ok(Json(delivery_view(delivery)))
}

fn parse_content_range(value: &str) -> Option<(u64, u64, u64)> {
    let spec = value.trim().strip_prefix("bytes ")?;
    let (range, total) = spec.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    let total: u64 = total.trim().parse().ok()?;
    if end < start || end >= total {
        return None;
    }
    Some((start, end, total))
}

pub async fn upload_file(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Path((delivery_id, file_id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<serde_json::Value>> {
    require_creator(&state, &headers)?;
    let range_header = headers
        .get("Content-Range")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ReceiverError::bad("缺少 Content-Range，无法确定写入位置。"))?;
    let (start, end, total) = parse_content_range(range_header)
        .ok_or_else(|| ReceiverError::bad("Content-Range 格式不正确。"))?;

    let (target_dir, expected_sha, size, received) = {
        let deliveries = state.deliveries.lock().unwrap();
        let delivery = deliveries
            .get(&delivery_id)
            .ok_or_else(|| ReceiverError::not_found("没有这次交付的记录。"))?;
        if delivery.status == "completed" {
            return Err(ReceiverError::bad("这次交付已经完成。"));
        }
        let file = delivery
            .files
            .iter()
            .find(|f| f.file_id == file_id)
            .ok_or_else(|| ReceiverError::not_found("交付清单里没有这个文件。"))?;
        (
            PathBuf::from(&delivery.target_dir),
            file.sha256.clone(),
            file.size,
            file.received,
        )
    };

    if total != size {
        return Err(ReceiverError::bad("文件大小与交付清单不一致。"));
    }
    if start != received {
        return Err(ReceiverError::new(
            StatusCode::CONFLICT,
            "offset_mismatch",
            format!("写入位置不匹配：接收端已收到 {received} 字节，请从该位置继续。"),
        ));
    }
    if end + 1 - start != body.len() as u64 {
        return Err(ReceiverError::bad(
            "本次上传的数据长度与 Content-Range 不一致。",
        ));
    }
    if received + body.len() as u64 > size {
        return Err(ReceiverError::bad("上传的数据超出了文件大小。"));
    }

    let rel = safe_rel_path(&file_id_rel(&state, &delivery_id, &file_id)?)
        .ok_or_else(|| ReceiverError::bad("文件路径不安全。"))?;
    let path = target_dir.join(rel);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| {
            ReceiverError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_error",
                format!("无法创建文件夹：{e}"),
            )
        })?;
    }

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .await
        .map_err(|e| {
            ReceiverError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_error",
                format!("无法写入文件 {}：{e}", path.display()),
            )
        })?;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|e| {
            ReceiverError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_error",
                e.to_string(),
            )
        })?;
    file.write_all(&body).await.map_err(|e| {
        ReceiverError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "storage_error",
            format!("写入文件失败（可能是磁盘空间不足）：{e}"),
        )
    })?;
    file.flush().await.map_err(|e| {
        ReceiverError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "storage_error",
            format!("写入文件失败（可能是磁盘空间不足）：{e}"),
        )
    })?;
    drop(file);

    let new_received = received + body.len() as u64;
    let mut status = "transferring".to_string();
    let mut error = None;
    if new_received == size {
        let (actual_size, actual_sha) = file_sha256(&path).await.map_err(|e| {
            ReceiverError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_error",
                format!("无法校验文件：{e}"),
            )
        })?;
        if actual_size != size || actual_sha != expected_sha {
            let _ = tokio::fs::remove_file(&path).await;
            status = "failed".into();
            error = Some("文件内容与审核通过的版本不一致，已丢弃。".to_string());
        } else {
            status = "completed".into();
        }
    }

    let mut deliveries = state.deliveries.lock().unwrap();
    let delivery = deliveries.get_mut(&delivery_id).unwrap();
    let file_state = delivery
        .files
        .iter_mut()
        .find(|f| f.file_id == file_id)
        .unwrap();
    if status == "failed" {
        file_state.received = 0;
        file_state.status = "failed".into();
        delivery.received_bytes = delivery.files.iter().map(|f| f.received).sum();
        delivery.status = "failed".into();
        delivery.error = error.clone();
        drop(deliveries);
        state.persist_deliveries();
        return Err(ReceiverError::new(
            StatusCode::CONFLICT,
            "checksum_mismatch",
            "文件内容与审核通过的版本不一致，已丢弃。请重新发起交付。",
        ));
    }
    file_state.received = new_received;
    file_state.status = status;
    delivery.received_bytes = delivery.files.iter().map(|f| f.received).sum();
    if delivery.files.iter().all(|f| f.status != "failed") {
        delivery.status = "receiving".into();
        delivery.error = None;
    }
    let view = delivery_view(delivery);
    drop(deliveries);
    state.persist_deliveries();
    state.emit("delivery.updated", view.clone());
    Ok(Json(view))
}

fn file_id_rel(state: &ReceiverState, delivery_id: &str, file_id: &str) -> Result<String> {
    let deliveries = state.deliveries.lock().unwrap();
    let delivery = deliveries
        .get(delivery_id)
        .ok_or_else(|| ReceiverError::not_found("没有这次交付的记录。"))?;
    delivery
        .files
        .iter()
        .find(|f| f.file_id == file_id)
        .map(|f| f.rel_path.clone())
        .ok_or_else(|| ReceiverError::not_found("交付清单里没有这个文件。"))
}

pub async fn commit_delivery(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>> {
    require_creator(&state, &headers)?;
    let (target_dir, files, project_name, version_label) = {
        let deliveries = state.deliveries.lock().unwrap();
        let delivery = deliveries
            .get(&id)
            .ok_or_else(|| ReceiverError::not_found("没有这次交付的记录。"))?;
        (
            PathBuf::from(&delivery.target_dir),
            delivery.files.clone(),
            delivery.project_name.clone(),
            delivery.version_label.clone(),
        )
    };

    let incomplete: Vec<String> = files
        .iter()
        .filter(|f| f.status != "completed")
        .map(|f| f.rel_path.clone())
        .collect();
    if !incomplete.is_empty() {
        return Err(ReceiverError::new(
            StatusCode::CONFLICT,
            "incomplete",
            format!("还有文件没有接收完整：{}", incomplete.join("、")),
        ));
    }

    for file in &files {
        let rel =
            safe_rel_path(&file.rel_path).ok_or_else(|| ReceiverError::bad("文件路径不安全。"))?;
        let path = target_dir.join(rel);
        let (size, sha) = file_sha256(&path).await.map_err(|e| {
            ReceiverError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_error",
                format!("无法校验文件 {}：{e}", path.display()),
            )
        })?;
        if size != file.size || sha != file.sha256 {
            return Err(ReceiverError::new(
                StatusCode::CONFLICT,
                "checksum_mismatch",
                format!(
                    "文件 {} 与审核通过的版本不一致，交付未完成。",
                    file.rel_path
                ),
            ));
        }
    }

    let manifest = json!({
        "project_name": project_name,
        "version_label": version_label,
        "delivered_at": now_iso(),
        "files": files.iter().map(|f| json!({
            "rel_path": f.rel_path,
            "size": f.size,
            "sha256": f.sha256,
        })).collect::<Vec<_>>(),
    });
    let manifest_path = target_dir.join("交付清单.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|e| {
        ReceiverError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "storage_error",
            format!("无法写入交付清单：{e}"),
        )
    })?;

    let view = {
        let mut deliveries = state.deliveries.lock().unwrap();
        let delivery = deliveries.get_mut(&id).unwrap();
        delivery.status = "completed".into();
        delivery.finished_at = Some(now_iso());
        delivery.error = None;
        delivery_view(delivery)
    };
    state.persist_deliveries();
    state.emit("delivery.updated", view.clone());
    Ok(Json(json!({
        "target_path": target_dir.to_string_lossy(),
        "manifest_path": manifest_path.to_string_lossy(),
        "file_count": files.len(),
        "delivery": view,
    })))
}

// ---------- 本机管理接口（接收端界面使用） ----------

pub async fn local_status(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>> {
    require_local(&state, &headers)?;
    let mut snapshot = state.snapshot();
    snapshot["lan_urls"] = json!(lan_addresses()
        .into_iter()
        .map(|ip| format!("http://{ip}:{}", state.config.lock().unwrap().http_port))
        .collect::<Vec<_>>());
    Ok(Json(snapshot))
}

pub async fn local_approve(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>> {
    require_local(&state, &headers)?;
    let token = random_token(40);
    let mut requests = state.pair_requests.lock().unwrap();
    let request = requests
        .get_mut(&id)
        .ok_or_else(|| ReceiverError::not_found("这个配对请求已经失效。"))?;
    request.status = "approved".into();
    request.token = Some(token.clone());
    let server_id = request.server_id.clone();
    let creator_name = request.creator_name.clone();
    drop(requests);

    {
        let mut creators = state.creators.lock().unwrap();
        creators.retain(|c| c.server_id != server_id);
        creators.push(PairedCreator {
            server_id,
            creator_name,
            token_hash: sha256_hex(token.as_bytes()),
            paired_at: now_iso(),
        });
    }
    state.persist_creators();
    state.emit(
        "pair.resolved",
        json!({ "request_id": id, "status": "approved" }),
    );
    Ok(Json(json!({ "status": "approved" })))
}

pub async fn local_deny(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>> {
    require_local(&state, &headers)?;
    let mut requests = state.pair_requests.lock().unwrap();
    let request = requests
        .get_mut(&id)
        .ok_or_else(|| ReceiverError::not_found("这个配对请求已经失效。"))?;
    request.status = "denied".into();
    drop(requests);
    state.emit(
        "pair.resolved",
        json!({ "request_id": id, "status": "denied" }),
    );
    Ok(Json(json!({ "status": "denied" })))
}

pub async fn local_revoke_creator(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Path(server_id): Path<String>,
) -> Result<Json<serde_json::Value>> {
    require_local(&state, &headers)?;
    state
        .creators
        .lock()
        .unwrap()
        .retain(|c| c.server_id != server_id);
    state.persist_creators();
    state.emit("creator.revoked", json!({ "server_id": server_id }));
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
pub struct UpdateConfigBody {
    pub name: Option<String>,
    pub receive_root: Option<String>,
}

pub async fn local_update_config(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
    Json(body): Json<UpdateConfigBody>,
) -> Result<Json<serde_json::Value>> {
    require_local(&state, &headers)?;
    if let Some(root) = body
        .receive_root
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        let path = PathBuf::from(root);
        std::fs::create_dir_all(&path)
            .map_err(|e| ReceiverError::bad(format!("无法使用这个文件夹保存交付文件：{e}")))?;
        let mut config = state.config.lock().unwrap();
        config.receive_root = path.to_string_lossy().to_string();
    }
    if let Some(name) = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        state.config.lock().unwrap().name = name.to_string();
    }
    state.persist_config();
    state.emit("config.updated", json!({}));
    Ok(Json(state.snapshot()))
}

pub async fn local_events(
    State(state): State<Arc<ReceiverState>>,
    headers: HeaderMap,
) -> Result<
    axum::response::sse::Sse<
        impl futures_core::Stream<
            Item = std::result::Result<axum::response::sse::Event, std::convert::Infallible>,
        >,
    >,
> {
    require_local(&state, &headers)?;
    use tokio_stream::wrappers::BroadcastStream;
    use tokio_stream::StreamExt;
    let receiver = state.events.subscribe();
    let stream = BroadcastStream::new(receiver).filter_map(|message| {
        let event = message.ok()?;
        serde_json::to_string(&event).ok().map(|data| {
            Ok(axum::response::sse::Event::default()
                .event("update")
                .data(data))
        })
    });
    Ok(axum::response::sse::Sse::new(stream).keep_alive(
        axum::response::sse::KeepAlive::new().interval(std::time::Duration::from_secs(15)),
    ))
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{} {}", bytes, UNITS[idx])
    } else {
        format!("{value:.1} {}", UNITS[idx])
    }
}
