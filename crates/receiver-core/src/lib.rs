//! 接收端服务：既被桌面应用内嵌启动，也可以独立运行用于自动化测试。

pub mod api;
pub mod state;

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use axum::Router;
use tokio::net::UdpSocket;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

pub use state::{ReceiverConfig, ReceiverState};

pub struct RunningReceiver {
    pub port: u16,
    pub admin_token: String,
    pub state: Arc<ReceiverState>,
    handle: tokio::task::JoinHandle<()>,
}

impl RunningReceiver {
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub async fn shutdown(self) {
        self.handle.abort();
        let _ = self.handle.await;
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReceiverOptions {
    pub data_dir: Option<PathBuf>,
    pub receive_root: Option<PathBuf>,
    pub port: Option<u16>,
    pub name: Option<String>,
    pub discovery: bool,
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("GLX_REVIEW_RECEIVER_DATA_DIR") {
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
    base.join("glx-review-receiver")
}

pub fn default_receive_root() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    home.join("Documents").join("提审接收")
}

pub async fn start(options: ReceiverOptions) -> Result<RunningReceiver, String> {
    let data_dir = options.data_dir.unwrap_or_else(default_data_dir);
    let default_root = options.receive_root.unwrap_or_else(default_receive_root);
    let state = ReceiverState::load(data_dir, default_root);

    if let Some(name) = options.name {
        state.config.lock().unwrap().name = name;
        state.persist_config();
    }
    let preferred = options
        .port
        .unwrap_or_else(|| state.config.lock().unwrap().http_port);
    let mut listener = None;
    let mut port = preferred;
    for candidate in preferred..preferred + 20 {
        match tokio::net::TcpListener::bind(("0.0.0.0", candidate)).await {
            Ok(bound) => {
                listener = Some(bound);
                port = candidate;
                break;
            }
            Err(_) => continue,
        }
    }
    let listener = listener
        .ok_or_else(|| format!("无法监听端口 {preferred}，请关闭占用该端口的程序后重试。"))?;
    state.config.lock().unwrap().http_port = port;
    state.persist_config();

    let router = build_router(state.clone());
    let handle = tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            tracing::error!("接收端服务停止：{err}");
        }
    });

    if options.discovery {
        let discovery_state = state.clone();
        tokio::spawn(async move {
            if let Err(err) = run_discovery_responder(discovery_state, port).await {
                tracing::warn!("局域网发现服务不可用：{err}");
            }
        });
    }

    let admin_token = state.config.lock().unwrap().admin_token.clone();
    Ok(RunningReceiver {
        port,
        admin_token,
        state,
        handle,
    })
}

pub fn build_router(state: Arc<ReceiverState>) -> Router {
    Router::new()
        .route("/v1/pair/request", post(api::pair_request))
        .route("/v1/pair/status", get(api::pair_status))
        .route("/v1/ping", post(api::ping))
        .route("/v1/deliveries", post(api::begin_delivery))
        .route("/v1/deliveries/{id}", get(api::delivery_status))
        .route("/v1/deliveries/{id}/files/{file_id}", put(api::upload_file))
        .route("/v1/deliveries/{id}/commit", post(api::commit_delivery))
        .route("/local/status", get(api::local_status))
        .route("/local/events", get(api::local_events))
        .route(
            "/local/pair-requests/{id}/approve",
            post(api::local_approve),
        )
        .route("/local/pair-requests/{id}/deny", post(api::local_deny))
        .route(
            "/local/creators/{server_id}/revoke",
            post(api::local_revoke_creator),
        )
        .route("/local/config", post(api::local_update_config))
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024))
        .layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::predicate(|origin, _| {
                    origin
                        .to_str()
                        .map(|value| {
                            value.starts_with("http://tauri.localhost")
                                || value.starts_with("tauri://localhost")
                                || value.starts_with("http://127.0.0.1:")
                                || value.starts_with("http://localhost:")
                        })
                        .unwrap_or(false)
                }))
                .allow_methods(Any)
                .allow_headers(Any)
                .expose_headers(Any),
        )
        .with_state(state)
}

async fn run_discovery_responder(state: Arc<ReceiverState>, port: u16) -> std::io::Result<()> {
    let socket = UdpSocket::bind(("0.0.0.0", state::DISCOVERY_PORT)).await?;
    let mut buffer = vec![0u8; 2048];
    loop {
        let (len, addr) = socket.recv_from(&mut buffer).await?;
        if &buffer[..len] != state::DISCOVERY_PROBE.as_bytes() {
            continue;
        }
        let config = state.config.lock().unwrap().clone();
        let reply = serde_json::json!({
            "service": "glx-review-receiver",
            "device_id": config.device_id,
            "name": config.name,
            "http_port": port,
            "app_version": state::APP_VERSION,
        });
        let _ = socket.send_to(reply.to_string().as_bytes(), addr).await;
    }
}
