use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::auth;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Debug, Deserialize, Default)]
pub struct FileQuery {
    pub token: Option<String>,
    #[serde(default)]
    pub download: Option<String>,
}

pub async fn serve_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<FileQuery>,
    AxumPath(file_id): AxumPath<String>,
) -> ApiResult<Response> {
    let token = auth::extract_token(&headers, query.token.as_deref())
        .ok_or_else(|| ApiError::Unauthorized("缺少访问凭证。".into()))?;
    let wants_download = query.download.as_deref() == Some("1");

    let file = if token == state.admin_token {
        state.with_db(|db| db.get_file(&file_id))?
    } else {
        let device = auth::require_authorized_device(&state, &headers, query.token.as_deref())?;
        if wants_download && !device.can_download {
            return Err(ApiError::Forbidden(
                "创作者没有为这台设备开启下载权限，如需下载请让创作者在设备管理中开启。".into(),
            ));
        }
        state.with_db(|db| {
            let file = db.get_file(&file_id)?;
            if !db.is_assigned(&file.version_id, &device.id)? {
                return Err(ApiError::Forbidden(
                    "这个文件不属于分配给这台设备的审核任务。".into(),
                ));
            }
            Ok(file)
        })?
    };

    let path = std::path::PathBuf::from(&file.storage_path);
    let metadata = tokio::fs::metadata(&path)
        .await
        .map_err(|_| ApiError::NotFound("文件内容缺失，请让创作者重新提交这个版本。".into()))?;
    let total = metadata.len();

    let range_header = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_range);

    let (start, end) = match range_header {
        Some((start, end)) => {
            if start >= total {
                return Ok(StatusCode::RANGE_NOT_SATISFIABLE.into_response());
            }
            (start, end.min(total - 1))
        }
        None => (0, total.saturating_sub(1)),
    };
    let length = if total == 0 { 0 } else { end - start + 1 };

    let mut file_handle = tokio::fs::File::open(&path).await?;
    if start > 0 {
        file_handle.seek(std::io::SeekFrom::Start(start)).await?;
    }
    let stream = ReaderStream::new(file_handle.take(length));
    let body = Body::from_stream(stream);

    let mut response = Response::new(body);
    if range_header.is_some() {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    let headers_mut = response.headers_mut();
    let content_type = if file.mime.starts_with("text/") {
        "text/plain; charset=utf-8".to_string()
    } else {
        file.mime.clone()
    };
    headers_mut.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&content_type)
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    headers_mut.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers_mut.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&length.to_string()).unwrap(),
    );
    headers_mut.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=600"),
    );
    headers_mut.insert(
        "X-Content-Type-Options",
        HeaderValue::from_static("nosniff"),
    );
    if range_header.is_some() {
        headers_mut.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")).unwrap(),
        );
    }
    let disposition = if wants_download {
        "attachment"
    } else {
        "inline"
    };
    let encoded_name = urlencode(&file.name);
    headers_mut.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "{disposition}; filename=\"file\"; filename*=UTF-8''{encoded_name}"
        ))
        .unwrap_or(HeaderValue::from_static("inline")),
    );
    Ok(response)
}

fn parse_range(value: &str) -> Option<(u64, u64)> {
    let spec = value.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start, end) = first.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = if end.trim().is_empty() {
        u64::MAX
    } else {
        end.trim().parse().ok()?
    };
    Some((start, end))
}

fn urlencode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
