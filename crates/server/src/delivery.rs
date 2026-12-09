use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::error::ApiError;
use crate::state::AppState;

const CHUNK_SIZE: u64 = 4 * 1024 * 1024;

pub struct DeliveryTarget {
    pub device_id: String,
    pub device_name: String,
    pub base_url: String,
    pub token: String,
}

fn target_for(state: &AppState, device_id: &str) -> Result<DeliveryTarget, String> {
    let (device, token) = state
        .with_db(|db| {
            let device = db.get_device(device_id)?;
            let token = db.device_pair_token(device_id)?;
            Ok((device, token))
        })
        .map_err(|e| e.to_string())?;
    if device.status != "authorized" {
        return Err("接收电脑的授权已被取消，无法继续交付。".into());
    }
    let token = token.ok_or_else(|| "接收电脑的配对信息已失效，请重新连接。".to_string())?;
    let host = device
        .host
        .ok_or_else(|| "接收电脑地址未知，请重新连接。".to_string())?;
    let port = device.port.unwrap_or(8788);
    Ok(DeliveryTarget {
        device_id: device.id,
        device_name: device.name,
        base_url: format!("http://{host}:{port}"),
        token,
    })
}

/// 把一个已批准的版本完整传输到接收端。失败时保留进度，可通过重试继续。
pub async fn run_delivery(state: Arc<AppState>, delivery_id: String) {
    {
        let mut active = state.active_deliveries.lock().unwrap();
        if !active.insert(delivery_id.clone()) {
            return;
        }
    }
    let result = run_delivery_inner(&state, &delivery_id).await;
    {
        let mut active = state.active_deliveries.lock().unwrap();
        active.remove(&delivery_id);
    }
    if let Err(message) = result {
        let _ = state
            .with_db(|db| db.set_delivery_status(&delivery_id, "failed", Some(&message), None));
        emit_delivery(&state, &delivery_id);
    }
}

async fn run_delivery_inner(state: &Arc<AppState>, delivery_id: &str) -> Result<(), String> {
    let target = target_for(state, &delivery_id_device(state, delivery_id)?)?;
    set_status(state, delivery_id, "transferring", None, None);

    let (version_label, project_name, manifest) = state
        .with_db(|db| {
            let delivery = db.get_delivery(delivery_id)?;
            let files = db.delivery_files(delivery_id)?;
            let mut items = Vec::new();
            for file in files {
                let stored = db.get_file(&file.file_id)?;
                items.push(serde_json::json!({
                    "file_id": file.file_id,
                    "rel_path": file.rel_path,
                    "size": file.size,
                    "sha256": file.sha256,
                    "storage_path": stored.storage_path,
                }));
            }
            Ok((delivery.version_label, delivery.project_name, items))
        })
        .map_err(|e| e.to_string())?;

    // 交付前先确认快照与被批准的版本完全一致，避免把被改动的内容送出去。
    for item in &manifest {
        let path = item["storage_path"].as_str().unwrap_or_default();
        let expected_size = item["size"].as_i64().unwrap_or(0) as u64;
        let expected_sha = item["sha256"].as_str().unwrap_or_default();
        let (size, sha) = crate::snapshot::file_sha256(std::path::Path::new(path))
            .await
            .map_err(|e| format!("无法读取版本文件 {}：{e}", item["rel_path"]))?;
        if size != expected_size || sha != expected_sha {
            return Err(format!(
                "版本文件 {} 与审核通过时的内容不一致，已停止交付。请重新提交审核。",
                item["rel_path"]
            ));
        }
    }

    let total_bytes: i64 = manifest.iter().filter_map(|i| i["size"].as_i64()).sum();
    let begin = serde_json::json!({
        "delivery_id": delivery_id,
        "project_name": project_name,
        "version_label": version_label,
        "total_bytes": total_bytes,
        "files": manifest.iter().map(|item| serde_json::json!({
            "file_id": item["file_id"],
            "rel_path": item["rel_path"],
            "size": item["size"],
            "sha256": item["sha256"],
        })).collect::<Vec<_>>(),
    });

    let client = &state.http;
    let response = client
        .post(format!("{}/v1/deliveries", target.base_url))
        .bearer_auth(&target.token)
        .json(&begin)
        .send()
        .await
        .map_err(|e| format!("无法连接接收电脑 {}：{e}", target.device_name))?;
    if !response.status().is_success() {
        return Err(receiver_error(response, "接收电脑拒绝了本次交付").await);
    }

    for item in &manifest {
        let file_id = item["file_id"].as_str().unwrap_or_default().to_string();
        let rel_path = item["rel_path"].as_str().unwrap_or_default().to_string();
        let size = item["size"].as_i64().unwrap_or(0);
        let path = std::path::PathBuf::from(item["storage_path"].as_str().unwrap_or_default());

        let remote = fetch_remote_state(client, &target, delivery_id).await?;
        let already = remote
            .get("files")
            .and_then(|files| files.as_array())
            .and_then(|files| {
                files
                    .iter()
                    .find(|f| f["file_id"].as_str() == Some(file_id.as_str()))
            })
            .and_then(|f| f["received_bytes"].as_i64())
            .unwrap_or(0);

        if already < size {
            set_file_progress(state, delivery_id, &file_id, already, "transferring");
            let mut offset = already as u64;
            while offset < size as u64 {
                let end = (offset + CHUNK_SIZE).min(size as u64);
                let data = read_range(&path, offset, end).await?;
                let response = client
                    .put(format!(
                        "{}/v1/deliveries/{delivery_id}/files/{file_id}",
                        target.base_url
                    ))
                    .bearer_auth(&target.token)
                    .header(
                        "Content-Range",
                        format!("bytes {}-{}/{}", offset, end - 1, size),
                    )
                    .body(data)
                    .send()
                    .await
                    .map_err(|e| {
                        format!("传输 {rel_path} 时连接中断：{e}。可以点击“继续传输”从断点恢复。")
                    })?;
                if !response.status().is_success() {
                    return Err(receiver_error(response, &format!("传输 {rel_path} 失败")).await);
                }
                offset = end;
                set_file_progress(state, delivery_id, &file_id, offset as i64, "transferring");
                let transferred_total = recompute_total(state, delivery_id)?;
                let _ =
                    state.with_db(|db| db.set_delivery_progress(delivery_id, transferred_total));
                emit_delivery(state, delivery_id);
            }
        }
        set_file_progress(state, delivery_id, &file_id, size, "completed");
    }

    let response = client
        .post(format!(
            "{}/v1/deliveries/{delivery_id}/commit",
            target.base_url
        ))
        .bearer_auth(&target.token)
        .send()
        .await
        .map_err(|e| format!("无法与接收电脑确认交付结果：{e}"))?;
    if !response.status().is_success() {
        return Err(receiver_error(response, "接收电脑未能完成交付").await);
    }
    let body: serde_json::Value = response.json().await.unwrap_or_default();
    let target_path = body
        .get("target_path")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let _ = state.with_db(|db| {
        db.set_delivery_progress(delivery_id, total_bytes)?;
        db.set_delivery_status(delivery_id, "completed", None, Some(&target_path))
    });
    let _ = state.with_db(|db| db.touch_device(&target.device_id));
    emit_delivery(state, delivery_id);
    Ok(())
}

fn delivery_id_device(state: &AppState, delivery_id: &str) -> Result<String, String> {
    state
        .with_db(|db| db.get_delivery(delivery_id))
        .map(|d| d.device_id)
        .map_err(|e| e.to_string())
}

fn recompute_total(state: &AppState, delivery_id: &str) -> Result<i64, String> {
    state
        .with_db(|db| {
            let files = db.delivery_files(delivery_id)?;
            Ok(files.iter().map(|f| f.transferred_bytes).sum())
        })
        .map_err(|e| e.to_string())
}

fn set_status(
    state: &AppState,
    delivery_id: &str,
    status: &str,
    error: Option<&str>,
    target_path: Option<&str>,
) {
    let _ = state.with_db(|db| db.set_delivery_status(delivery_id, status, error, target_path));
    emit_delivery(state, delivery_id);
}

fn set_file_progress(state: &AppState, delivery_id: &str, file_id: &str, bytes: i64, status: &str) {
    let _ = state.with_db(|db| db.set_delivery_file_progress(delivery_id, file_id, bytes, status));
}

pub fn emit_delivery(state: &AppState, delivery_id: &str) {
    if let Ok(delivery) = state.with_db(|db| db.get_delivery(delivery_id)) {
        state.emit(
            "delivery.updated",
            serde_json::json!({ "delivery": delivery }),
            None,
        );
    }
}

async fn fetch_remote_state(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    delivery_id: &str,
) -> Result<serde_json::Value, String> {
    let response = client
        .get(format!("{}/v1/deliveries/{delivery_id}", target.base_url))
        .bearer_auth(&target.token)
        .send()
        .await
        .map_err(|e| format!("无法连接接收电脑：{e}"))?;
    if !response.status().is_success() {
        return Err(receiver_error(response, "无法获取接收进度").await);
    }
    response
        .json::<serde_json::Value>()
        .await
        .map_err(|e| format!("接收电脑返回了无法识别的数据：{e}"))
}

async fn read_range(path: &std::path::Path, start: u64, end: u64) -> Result<Vec<u8>, String> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|e| format!("无法读取版本文件 {}：{e}", path.display()))?;
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|e| format!("读取版本文件失败：{e}"))?;
    let mut buffer = vec![0u8; (end - start) as usize];
    file.read_exact(&mut buffer)
        .await
        .map_err(|e| format!("读取版本文件失败：{e}"))?;
    Ok(buffer)
}

async fn receiver_error(response: reqwest::Response, fallback: &str) -> String {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) {
        if let Some(message) = parsed
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return format!("{message}（接收端返回 {status}）");
        }
    }
    format!("{fallback}（接收端返回 {status}）")
}

/// 接收端在线探测，用于界面显示在线状态与可用空间。
pub async fn ping_receiver(
    state: &AppState,
    device_id: &str,
) -> Result<serde_json::Value, ApiError> {
    let target = target_for(state, device_id).map_err(ApiError::BadRequest)?;
    let response = state
        .http
        .post(format!("{}/v1/ping", target.base_url))
        .bearer_auth(&target.token)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| ApiError::BadRequest(format!("接收电脑无响应：{e}")))?;
    if !response.status().is_success() {
        return Err(ApiError::BadRequest(
            receiver_error(response, "接收电脑拒绝了请求").await,
        ));
    }
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| ApiError::Internal(format!("接收电脑返回了无法识别的数据：{e}")))?;
    let _ = state.with_db(|db| {
        db.touch_device(device_id)?;
        if let Some(root) = body.get("receive_root").and_then(|v| v.as_str()) {
            let port = target
                .base_url
                .rsplit(':')
                .next()
                .unwrap_or("8788")
                .to_string();
            let host = target
                .base_url
                .trim_start_matches("http://")
                .trim_end_matches(&format!(":{port}"))
                .to_string();
            db.set_device_endpoint(device_id, &host, port.parse().unwrap_or(8788), Some(root))?;
        }
        Ok(())
    });
    Ok(body)
}
