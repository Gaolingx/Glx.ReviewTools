use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::db::STORE_DIR_NAME;
use crate::error::{ApiError, ApiResult};
use crate::models::{PlannedFile, VersionItemInput, VersionPlan};
use crate::util;

/// 把用户选择的文件/文件夹展开成确定的文件清单（提交前即可展示）。
pub fn plan_version(items: &[VersionItemInput], free_bytes: u64) -> ApiResult<VersionPlan> {
    if items.is_empty() {
        return Err(ApiError::BadRequest(
            "请先选择要提交审核的文件或文件夹。".into(),
        ));
    }
    let mut files: Vec<PlannedFile> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut skipped: Vec<String> = Vec::new();

    for item in items {
        let path = PathBuf::from(&item.path);
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                return Err(ApiError::BadRequest(format!(
                    "找不到所选内容：{}",
                    path.display()
                )))
            }
        };
        if meta.is_file() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "未命名文件".into());
            let rel = unique_rel_path(&mut used, &name);
            files.push(planned_file(&path, rel, meta.len()));
        } else if meta.is_dir() {
            let root_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "文件夹".into());
            let mut entries = Vec::new();
            collect_dir(&path, &mut entries, &mut skipped)?;
            entries.sort();
            for entry in entries {
                let rel_inside = entry
                    .strip_prefix(&path)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let rel = unique_rel_path(&mut used, &format!("{root_name}/{rel_inside}"));
                let size = std::fs::metadata(&entry).map(|m| m.len()).unwrap_or(0);
                files.push(planned_file(&entry, rel, size));
            }
        }
    }

    if files.is_empty() {
        return Err(ApiError::BadRequest(
            "所选文件夹里没有可以提交的文件，请重新选择。".into(),
        ));
    }

    let total_bytes: u64 = files.iter().map(|f| f.size).sum();
    Ok(VersionPlan {
        file_count: files.len(),
        files,
        total_bytes,
        skipped,
        free_bytes,
    })
}

fn planned_file(path: &Path, rel_path: String, size: u64) -> PlannedFile {
    let (mime, kind) = util::classify(path);
    PlannedFile {
        source_path: path.to_string_lossy().to_string(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        rel_path,
        mime,
        kind: kind.as_str().to_string(),
        previewable: kind.previewable(),
        size,
    }
}

fn unique_rel_path(used: &mut HashSet<String>, candidate: &str) -> String {
    if used.insert(candidate.to_string()) {
        return candidate.to_string();
    }
    let (stem, ext) = match candidate.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_string(), format!(".{ext}")),
        _ => (candidate.to_string(), String::new()),
    };
    let mut index = 2;
    loop {
        let next = format!("{stem} ({index}){ext}");
        if used.insert(next.clone()) {
            return next;
        }
        index += 1;
    }
}

fn collect_dir(dir: &Path, out: &mut Vec<PathBuf>, skipped: &mut Vec<String>) -> ApiResult<()> {
    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == STORE_DIR_NAME || name.starts_with(".DS_Store") || name == "Thumbs.db" {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            skipped.push(format!("{}（链接，已跳过）", path.display()));
            continue;
        }
        if file_type.is_dir() {
            collect_dir(&path, out, skipped)?;
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// 复制到版本快照目录并同时计算 sha256。快照一旦生成就不再受工作区文件影响。
pub async fn copy_to_snapshot(src: &Path, dst: &Path) -> ApiResult<(u64, String)> {
    if let Some(parent) = dst.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut reader = tokio::fs::File::open(src)
        .await
        .map_err(|e| ApiError::BadRequest(format!("无法读取文件 {}：{e}", src.display())))?;
    let mut writer = tokio::fs::File::create(dst)
        .await
        .map_err(|e| ApiError::Internal(format!("无法写入版本快照 {}：{e}", dst.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        writer.write_all(&buffer[..read]).await?;
        total += read as u64;
    }
    writer.flush().await?;
    Ok((total, hex::encode(hasher.finalize())))
}

pub async fn file_sha256(path: &Path) -> ApiResult<(u64, String)> {
    let mut reader = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    Ok((total, hex::encode(hasher.finalize())))
}
