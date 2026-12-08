use axum::http::HeaderMap;

use crate::error::{ApiError, ApiResult};
use crate::models::Device;
use crate::state::AppState;
use crate::util;

pub fn extract_token(headers: &HeaderMap, query_token: Option<&str>) -> Option<String> {
    if let Some(value) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(token) = value.strip_prefix("Bearer ") {
            let token = token.trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    query_token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

pub fn require_admin(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> ApiResult<()> {
    let token = extract_token(headers, query_token)
        .ok_or_else(|| ApiError::Unauthorized("缺少访问凭证，请重新打开创作者页面。".into()))?;
    if token == state.admin_token {
        Ok(())
    } else {
        Err(ApiError::Unauthorized(
            "访问凭证无效或已过期，请重新打开创作者页面。".into(),
        ))
    }
}

/// 任何状态的设备都可以通过自己的令牌识别身份（用于“等待授权”页面）。
pub fn identify_device(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> ApiResult<Device> {
    let token = extract_token(headers, query_token)
        .ok_or_else(|| ApiError::Unauthorized("缺少设备凭证，请重新加入。".into()))?;
    let hash = util::sha256_hex(token.as_bytes());
    let device = state.with_db(|db| db.find_device_by_token_hash(&hash))?;
    device.ok_or_else(|| ApiError::Unauthorized("设备凭证无效，请重新加入。".into()))
}

/// 只有被授权的设备才能查看任务与文件。
pub fn require_authorized_device(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> ApiResult<Device> {
    let device = identify_device(state, headers, query_token)?;
    if device.status != "authorized" {
        return Err(ApiError::Forbidden(match device.status.as_str() {
            "pending" => "这台设备还没有被创作者授权，暂时无法查看审核任务。".into(),
            _ => "这台设备的授权已被取消，无法继续查看审核任务。".into(),
        }));
    }
    let _ = state.with_db(|db| db.touch_device(&device.id));
    Ok(device)
}
