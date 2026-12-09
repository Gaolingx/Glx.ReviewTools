use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn parse_iso(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn random_token(len: usize) -> String {
    use rand::RngExt;
    const CHARS: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    (0..len)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

pub fn random_code() -> String {
    use rand::RngExt;
    let mut rng = rand::rng();
    format!("{:06}", rng.random_range(0..1_000_000))
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "创作者电脑".to_string())
}

/// 本机在局域网中可能被访问到的地址。
pub fn lan_addresses() -> Vec<IpAddr> {
    let mut addrs: Vec<IpAddr> = if_addrs::get_if_addrs()
        .map(|list| {
            list.into_iter()
                .filter(|iface| !iface.is_loopback())
                .map(|iface| iface.ip())
                .filter(|ip| ip.is_ipv4())
                .collect()
        })
        .unwrap_or_default();
    addrs.sort();
    addrs.dedup();
    addrs
}

/// 把任意来源路径转换成安全的相对路径（拒绝绝对路径与目录穿越）。
pub fn safe_rel_path(input: &str) -> Option<PathBuf> {
    let normalized = input.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.trim().is_empty() {
            return None;
        }
        if part.contains(':') {
            return None;
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return None;
    }
    Some(out)
}

/// 把一个可能很长的路径压缩成适合界面展示的文本。
pub fn display_path(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// 规范化绝对路径（解析 `.`/`..`，不要求路径存在）。
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Video,
    Audio,
    Pdf,
    Text,
    Office,
    Archive,
    Other,
}

impl FileKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            FileKind::Image => "image",
            FileKind::Video => "video",
            FileKind::Audio => "audio",
            FileKind::Pdf => "pdf",
            FileKind::Text => "text",
            FileKind::Office => "office",
            FileKind::Archive => "archive",
            FileKind::Other => "other",
        }
    }

    /// 该类型能否在浏览器里直接预览。
    pub fn previewable(&self) -> bool {
        matches!(
            self,
            FileKind::Image | FileKind::Video | FileKind::Audio | FileKind::Pdf | FileKind::Text
        )
    }
}

pub fn classify(path: &Path) -> (String, FileKind) {
    let mime = mime_guess::from_path(path)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "avif" | "heic" => {
            FileKind::Image
        }
        "mp4" | "mov" | "webm" | "mkv" | "avi" | "m4v" => FileKind::Video,
        "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "opus" => FileKind::Audio,
        "pdf" => FileKind::Pdf,
        "txt" | "md" | "markdown" | "json" | "csv" | "tsv" | "log" | "yml" | "yaml" | "xml"
        | "ini" | "toml" | "srt" | "vtt" | "html" | "htm" | "css" | "js" | "ts" | "py" | "rs"
        | "sql" | "sh" => FileKind::Text,
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pages" | "numbers" | "key" => {
            FileKind::Office
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "dmg" => FileKind::Archive,
        _ => {
            if mime.starts_with("image/") {
                FileKind::Image
            } else if mime.starts_with("video/") {
                FileKind::Video
            } else if mime.starts_with("audio/") {
                FileKind::Audio
            } else if mime == "application/pdf" {
                FileKind::Pdf
            } else if mime.starts_with("text/") {
                FileKind::Text
            } else {
                FileKind::Other
            }
        }
    };
    // HTML 一律按纯文本处理，避免在审核端执行脚本。
    let mime = if kind == FileKind::Text && mime == "text/html" {
        "text/plain; charset=utf-8".to_string()
    } else {
        mime
    };
    (mime, kind)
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
