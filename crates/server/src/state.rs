use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tokio::sync::broadcast;

use crate::config::ServerConfig;
use crate::db::WorkspaceDb;
use crate::error::{ApiError, ApiResult};
use crate::models::Device;
use crate::util;

#[derive(Debug, Clone, Serialize)]
pub struct ServerEvent {
    pub kind: String,
    pub payload: serde_json::Value,
    /// 为空表示仅创作者可见；非空表示这些审核设备也会收到。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<String>>,
}

pub struct PairingState {
    pub code: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub config: Mutex<ServerConfig>,
    pub db: Mutex<Option<WorkspaceDb>>,
    pub events: broadcast::Sender<ServerEvent>,
    pub pairing: Mutex<Option<PairingState>>,
    pub http: reqwest::Client,
    pub port: u16,
    pub server_id: String,
    pub host_name: String,
    pub admin_token: String,
    pub streams: Mutex<HashMap<String, usize>>,
    pub active_deliveries: Mutex<HashSet<String>>,
    pub web_root: Option<PathBuf>,
}

impl AppState {
    pub fn new(
        data_dir: PathBuf,
        config: ServerConfig,
        port: u16,
        web_root: Option<PathBuf>,
    ) -> std::sync::Arc<AppState> {
        let (events, _) = broadcast::channel(256);
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .expect("无法创建 HTTP 客户端");
        std::sync::Arc::new(AppState {
            data_dir,
            admin_token: config.admin_token.clone(),
            server_id: config.server_id.clone(),
            host_name: config.host_name.clone(),
            config: Mutex::new(config),
            db: Mutex::new(None),
            events,
            pairing: Mutex::new(None),
            http,
            port,
            streams: Mutex::new(HashMap::new()),
            active_deliveries: Mutex::new(HashSet::new()),
            web_root,
        })
    }

    pub fn emit(&self, kind: &str, payload: serde_json::Value, devices: Option<Vec<String>>) {
        let _ = self.events.send(ServerEvent {
            kind: kind.to_string(),
            payload,
            devices,
        });
    }

    /// 在同步闭包中访问当前工作区数据库；未选择工作区时给出明确提示。
    pub fn with_db<R>(&self, f: impl FnOnce(&WorkspaceDb) -> ApiResult<R>) -> ApiResult<R> {
        let guard = self.db.lock().unwrap();
        let db = guard.as_ref().ok_or_else(|| {
            ApiError::BadRequest("尚未选择工作区，请先在页面上选择工作区。".into())
        })?;
        f(db)
    }

    pub fn try_with_db<R>(&self, f: impl FnOnce(&WorkspaceDb) -> ApiResult<R>) -> Option<R> {
        let guard = self.db.lock().unwrap();
        guard.as_ref().and_then(|db| f(db).ok())
    }

    pub fn open_workspace(&self, path: &std::path::Path) -> ApiResult<()> {
        let db = WorkspaceDb::open(path)?;
        let mut guard = self.db.lock().unwrap();
        *guard = Some(db);
        drop(guard);
        let mut config = self.config.lock().unwrap();
        config.workspace = Some(path.to_string_lossy().to_string());
        config.save(&self.data_dir);
        Ok(())
    }

    pub fn db_guard(&self) -> MutexGuard<'_, Option<WorkspaceDb>> {
        self.db.lock().unwrap()
    }

    pub fn ensure_pairing(&self) -> PairingState {
        let mut guard = self.pairing.lock().unwrap();
        let now = chrono::Utc::now();
        if let Some(existing) = guard.as_ref() {
            if existing.expires_at > now {
                return PairingState {
                    code: existing.code.clone(),
                    expires_at: existing.expires_at,
                };
            }
        }
        let state = PairingState {
            code: util::random_code(),
            expires_at: now + chrono::Duration::minutes(30),
        };
        *guard = Some(PairingState {
            code: state.code.clone(),
            expires_at: state.expires_at,
        });
        state
    }

    pub fn reset_pairing(&self) -> PairingState {
        let mut guard = self.pairing.lock().unwrap();
        let state = PairingState {
            code: util::random_code(),
            expires_at: chrono::Utc::now() + chrono::Duration::minutes(30),
        };
        *guard = Some(PairingState {
            code: state.code.clone(),
            expires_at: state.expires_at,
        });
        state
    }

    pub fn consume_pairing(&self, code: &str) -> bool {
        let guard = self.pairing.lock().unwrap();
        match guard.as_ref() {
            Some(state) => state.code == code && state.expires_at > chrono::Utc::now(),
            None => false,
        }
    }

    pub fn stream_opened(&self, key: &str) {
        let mut guard = self.streams.lock().unwrap();
        *guard.entry(key.to_string()).or_insert(0) += 1;
    }

    pub fn stream_closed(&self, key: &str) {
        let mut guard = self.streams.lock().unwrap();
        if let Some(count) = guard.get_mut(key) {
            if *count > 0 {
                *count -= 1;
            }
            if *count == 0 {
                guard.remove(key);
            }
        }
    }

    pub fn has_stream(&self, key: &str) -> bool {
        self.streams.lock().unwrap().contains_key(key)
    }

    pub fn is_device_online(&self, device: &Device) -> bool {
        if self.has_stream(&device.id) {
            return true;
        }
        match device.last_seen_at.as_deref().and_then(util::parse_iso) {
            Some(seen) => (chrono::Utc::now() - seen).num_seconds() < 60,
            None => false,
        }
    }

    pub fn lan_urls(&self) -> Vec<String> {
        util::lan_addresses()
            .into_iter()
            .map(|ip| format!("http://{ip}:{}", self.port))
            .collect()
    }
}
