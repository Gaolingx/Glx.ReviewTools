//! 接收端（笔记本）服务：负责被发现、被配对，并接收创作者推送的正式交付文件。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;

pub const DEFAULT_HTTP_PORT: u16 = 8788;
pub const DISCOVERY_PORT: u16 = 8789;
pub const DISCOVERY_PROBE: &str = "glx-review-discover";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedCreator {
    pub server_id: String,
    pub creator_name: String,
    pub token_hash: String,
    pub paired_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiverConfig {
    pub device_id: String,
    pub name: String,
    pub receive_root: String,
    pub http_port: u16,
    pub admin_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairRequest {
    pub request_id: String,
    pub creator_name: String,
    pub server_id: String,
    pub status: String,
    pub created_at: String,
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileState {
    pub file_id: String,
    pub rel_path: String,
    pub size: u64,
    pub sha256: String,
    pub received: u64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryState {
    pub id: String,
    pub project_name: String,
    pub version_label: String,
    pub creator_name: String,
    pub server_id: String,
    pub target_dir: String,
    pub total_bytes: u64,
    pub received_bytes: u64,
    pub status: String,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub files: Vec<FileState>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReceiverEvent {
    pub kind: String,
    pub payload: serde_json::Value,
}

pub struct ReceiverState {
    pub data_dir: PathBuf,
    pub config: Mutex<ReceiverConfig>,
    pub pair_requests: Mutex<HashMap<String, PairRequest>>,
    pub creators: Mutex<Vec<PairedCreator>>,
    pub deliveries: Mutex<HashMap<String, DeliveryState>>,
    pub events: broadcast::Sender<ReceiverEvent>,
}

impl ReceiverState {
    pub fn load(data_dir: PathBuf, default_root: PathBuf) -> Arc<ReceiverState> {
        std::fs::create_dir_all(&data_dir).ok();
        let config_path = data_dir.join("receiver.json");
        let config = std::fs::read_to_string(&config_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<ReceiverConfig>(&raw).ok())
            .unwrap_or_else(|| ReceiverConfig {
                device_id: uuid::Uuid::new_v4().to_string(),
                name: host_name(),
                receive_root: default_root.to_string_lossy().to_string(),
                http_port: DEFAULT_HTTP_PORT,
                admin_token: random_token(32),
            });
        let creators: Vec<PairedCreator> = read_json(&data_dir.join("creators.json"));
        let deliveries: Vec<DeliveryState> = read_json(&data_dir.join("deliveries.json"));
        let (events, _) = broadcast::channel(256);
        Arc::new(ReceiverState {
            data_dir,
            config: Mutex::new(config),
            pair_requests: Mutex::new(HashMap::new()),
            creators: Mutex::new(creators),
            deliveries: Mutex::new(
                deliveries
                    .into_iter()
                    .map(|d| (d.id.clone(), d))
                    .collect::<HashMap<_, _>>(),
            ),
            events,
        })
    }

    pub fn emit(&self, kind: &str, payload: serde_json::Value) {
        let _ = self.events.send(ReceiverEvent {
            kind: kind.to_string(),
            payload,
        });
    }

    pub fn persist_creators(&self) {
        let creators = self.creators.lock().unwrap().clone();
        write_json(&self.data_dir.join("creators.json"), &creators);
    }

    pub fn persist_deliveries(&self) {
        let mut list: Vec<DeliveryState> =
            self.deliveries.lock().unwrap().values().cloned().collect();
        list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        write_json(&self.data_dir.join("deliveries.json"), &list);
    }

    pub fn persist_config(&self) {
        let config = self.config.lock().unwrap().clone();
        write_json(&self.data_dir.join("receiver.json"), &config);
    }

    pub fn receive_root(&self) -> PathBuf {
        PathBuf::from(self.config.lock().unwrap().receive_root.clone())
    }

    pub fn authorized(&self, token: &str) -> bool {
        let hash = sha256_hex(token.as_bytes());
        self.creators
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.token_hash == hash)
    }

    pub fn free_bytes(&self) -> u64 {
        fs2::available_space(self.receive_root()).unwrap_or(0)
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let config = self.config.lock().unwrap().clone();
        let pair_requests: Vec<PairRequest> = self
            .pair_requests
            .lock()
            .unwrap()
            .values()
            .filter(|r| r.status == "pending")
            .cloned()
            .collect();
        let creators = self.creators.lock().unwrap().clone();
        let mut deliveries: Vec<DeliveryState> =
            self.deliveries.lock().unwrap().values().cloned().collect();
        deliveries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        serde_json::json!({
            "device_id": config.device_id,
            "name": config.name,
            "receive_root": config.receive_root,
            "http_port": config.http_port,
            "app_version": APP_VERSION,
            "free_bytes": self.free_bytes(),
            "pair_requests": pair_requests,
            "creators": creators,
            "deliveries": deliveries,
        })
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Vec<T> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<T>>(&raw).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(path: &Path, value: &T) {
    if let Ok(raw) = serde_json::to_string_pretty(value) {
        let _ = std::fs::write(path, raw);
    }
}

pub fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "接收电脑".to_string())
}

pub fn random_token(len: usize) -> String {
    use rand::RngExt;
    const CHARS: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    (0..len)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn sanitize_segment(input: &str) -> String {
    let cleaned: String = input
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "未命名".to_string()
    } else {
        cleaned
    }
}

pub fn safe_rel_path(input: &str) -> Option<PathBuf> {
    let normalized = input.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') || part.trim().is_empty() {
            return None;
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

pub fn lan_addresses() -> Vec<String> {
    let mut addrs: Vec<String> = if_addrs::get_if_addrs()
        .map(|list| {
            list.into_iter()
                .filter(|iface| !iface.is_loopback())
                .map(|iface| iface.ip())
                .filter(|ip| ip.is_ipv4())
                .map(|ip| ip.to_string())
                .collect()
        })
        .unwrap_or_default();
    addrs.sort();
    addrs.dedup();
    addrs
}

pub async fn file_sha256(path: &Path) -> std::io::Result<(u64, String)> {
    use tokio::io::AsyncReadExt;
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    Ok((total, hex::encode(hasher.finalize())))
}
