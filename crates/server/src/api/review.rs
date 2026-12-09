use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Serialize;

use crate::api::admin::build_version_detail;
use crate::auth;
use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::state::AppState;
use crate::util;

#[derive(Debug, serde::Deserialize, Default)]
pub struct TokenQuery {
    pub token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct JoinResponse {
    pub device_id: String,
    pub token: String,
    pub status: String,
    pub name: String,
}

pub async fn join(
    State(state): State<Arc<AppState>>,
    Json(body): Json<JoinRequest>,
) -> ApiResult<Json<JoinResponse>> {
    let code = body.code.trim();
    if !state.consume_pairing(code) {
        return Err(ApiError::BadRequest(
            "配对码不正确或已过期。请在创作者页面上重新获取配对码。".into(),
        ));
    }
    let name = body.device_name.trim();
    if name.is_empty() {
        return Err(ApiError::BadRequest("请填写这台设备的名称。".into()));
    }
    let token = util::random_token(40);
    let token_hash = util::sha256_hex(token.as_bytes());
    let device = state.with_db(|db| {
        db.insert_device(
            name,
            "reviewer",
            body.platform.trim(),
            "pending",
            Some(&token_hash),
            None,
            None,
        )
    })?;
    let device = Device {
        online: true,
        ..device
    };
    state.emit(
        "device.updated",
        serde_json::json!({ "device": device }),
        Some(vec![device.id.clone()]),
    );
    Ok(Json(JoinResponse {
        device_id: device.id,
        token,
        status: device.status,
        name: device.name,
    }))
}

pub async fn session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Device>> {
    let device = auth::identify_device(&state, &headers, query.token.as_deref())?;
    let _ = state.with_db(|db| db.touch_device(&device.id));
    let mut device = state.with_db(|db| db.get_device(&device.id))?;
    device.online = true;
    Ok(Json(device))
}

#[derive(Debug, Serialize)]
pub struct ReviewTask {
    pub version: VersionSummary,
    pub project_name: String,
    pub project_id: String,
    pub my_pending_files: i64,
    pub my_changes_requested: i64,
    pub comment_count: i64,
    pub is_latest: bool,
}

pub async fn tasks(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Json<Vec<ReviewTask>>> {
    let device = auth::require_authorized_device(&state, &headers, query.token.as_deref())?;
    let tasks = state.with_db(|db| {
        let mut stmt = db.conn.prepare(
            "SELECT v.id FROM versions v
             JOIN version_assignments a ON a.version_id = v.id
             WHERE a.device_id = ?1 ORDER BY v.created_at DESC",
        )?;
        let ids = stmt
            .query_map(rusqlite::params![device.id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut tasks = Vec::new();
        for version_id in ids {
            let version = db.get_version_summary(&version_id)?;
            let project = db.get_project(&version.project_id)?;
            let siblings = db.list_versions(&version.project_id)?;
            let latest_no = siblings.first().map(|v| v.version_no).unwrap_or(0);
            let my_pending_files: i64 = db.conn.query_row(
                "SELECT COUNT(*) FROM version_files f
                 WHERE f.version_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM file_reviews r WHERE r.file_id = f.id AND r.device_id = ?2)",
                rusqlite::params![version_id, device.id],
                |row| row.get(0),
            )?;
            let my_changes_requested: i64 = db.conn.query_row(
                "SELECT COUNT(*) FROM file_reviews r WHERE r.version_id = ?1 AND r.device_id = ?2 AND r.decision = 'changes_requested'",
                rusqlite::params![version_id, device.id],
                |row| row.get(0),
            )?;
            tasks.push(ReviewTask {
                is_latest: version.version_no == latest_no,
                comment_count: version.comment_count,
                my_pending_files,
                my_changes_requested,
                project_name: project.name,
                project_id: project.id,
                version,
            });
        }
        Ok(tasks)
    })?;
    Ok(Json(tasks))
}

pub async fn version_detail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<VersionDetail>> {
    let device = auth::require_authorized_device(&state, &headers, query.token.as_deref())?;
    state
        .with_db(|db| {
            if !db.is_assigned(&id, &device.id)? {
                return Err(ApiError::Forbidden("这个版本没有分配给这台设备。".into()));
            }
            build_version_detail(db, &id)
        })
        .map(Json)
}

pub async fn add_comment(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(file_id): AxumPath<String>,
    Json(body): Json<CommentRequest>,
) -> ApiResult<Json<Comment>> {
    let device = auth::require_authorized_device(&state, &headers, query.token.as_deref())?;
    let text = body.body.trim();
    if text.is_empty() {
        return Err(ApiError::BadRequest("评论内容不能为空。".into()));
    }
    let comment = state.with_db(|db| {
        let file = db.get_file(&file_id)?;
        if !db.is_assigned(&file.version_id, &device.id)? {
            return Err(ApiError::Forbidden("这个版本没有分配给这台设备。".into()));
        }
        db.insert_comment(
            &file.version_id,
            &file_id,
            Some(&device.id),
            &device.name,
            "reviewer",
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

fn validate_decision(decision: &str) -> ApiResult<&str> {
    match decision {
        "approved" | "changes_requested" | "pending" => Ok(decision),
        _ => Err(ApiError::BadRequest("未知的审核状态。".into())),
    }
}

pub async fn set_file_decision(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(file_id): AxumPath<String>,
    Json(body): Json<DecisionRequest>,
) -> ApiResult<Json<VersionDetail>> {
    let device = auth::require_authorized_device(&state, &headers, query.token.as_deref())?;
    let decision = validate_decision(body.decision.trim())?;
    let version_id = state.with_db(|db| {
        let file = db.get_file(&file_id)?;
        if !db.is_assigned(&file.version_id, &device.id)? {
            return Err(ApiError::Forbidden("这个版本没有分配给这台设备。".into()));
        }
        db.upsert_decision(&file.version_id, &file_id, &device.id, decision)?;
        Ok(file.version_id)
    })?;
    emit_version_changed(&state, &version_id)?;
    Ok(Json(
        state.with_db(|db| build_version_detail(db, &version_id))?,
    ))
}

pub async fn set_version_decision(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    AxumPath(version_id): AxumPath<String>,
    Json(body): Json<DecisionRequest>,
) -> ApiResult<Json<VersionDetail>> {
    let device = auth::require_authorized_device(&state, &headers, query.token.as_deref())?;
    let decision = validate_decision(body.decision.trim())?;
    state.with_db(|db| {
        if !db.is_assigned(&version_id, &device.id)? {
            return Err(ApiError::Forbidden("这个版本没有分配给这台设备。".into()));
        }
        let files = db.list_version_files(&version_id)?;
        for file in files {
            db.upsert_decision(&version_id, &file.id, &device.id, decision)?;
        }
        Ok(())
    })?;
    emit_version_changed(&state, &version_id)?;
    Ok(Json(
        state.with_db(|db| build_version_detail(db, &version_id))?,
    ))
}

fn emit_version_changed(state: &AppState, version_id: &str) -> ApiResult<()> {
    let (version, devices) = state.with_db(|db| {
        let version = db.get_version_summary(version_id)?;
        let devices = db.assigned_device_ids(version_id)?;
        Ok((version, devices))
    })?;
    state.emit(
        "version.updated",
        serde_json::json!({ "version": version }),
        Some(devices),
    );
    Ok(())
}
