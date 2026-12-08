use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 服务端自身的配置目录（记住工作区、端口与创作者令牌），与工作区数据分开存放。
pub fn app_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("GLX_REVIEW_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let base = if cfg!(target_os = "windows") {
        std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
            .unwrap_or_else(|_| PathBuf::from("."))
    } else {
        std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|_| PathBuf::from("."))
    };
    base.join("glx-review")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// 创作者（管理端）访问令牌，只有持有它才能管理项目与设备。
    pub admin_token: String,
    /// 上次选择的工作区目录。
    pub workspace: Option<String>,
    /// 上次成功监听的端口。
    pub port: Option<u16>,
    /// 本机标识，用于接收端配对与去重。
    pub server_id: String,
    /// 创作者主机显示名。
    pub host_name: String,
}

impl ServerConfig {
    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join("server.json")
    }

    pub fn load(data_dir: &Path) -> ServerConfig {
        let path = Self::config_path(data_dir);
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<ServerConfig>(&raw) {
                return cfg;
            }
        }
        let cfg = ServerConfig {
            admin_token: crate::util::random_token(32),
            workspace: None,
            port: None,
            server_id: uuid::Uuid::new_v4().to_string(),
            host_name: crate::util::host_name(),
        };
        cfg.save(data_dir);
        cfg
    }

    pub fn save(&self, data_dir: &Path) {
        let path = Self::config_path(data_dir);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(&path, raw);
        }
    }
}
