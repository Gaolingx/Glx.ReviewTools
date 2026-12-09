//! 局域网提审、审核与交付工具 —— 独立服务端。
//!
//! 服务端既可以作为独立进程运行（`review-server`），也可以被桌面端内嵌启动，
//! 两种方式暴露的是同一套 HTTP 接口，前端只通过 HTTP 与它通信。

pub mod api;
pub mod auth;
pub mod config;
pub mod db;
pub mod delivery;
pub mod discovery;
pub mod error;
pub mod models;
pub mod snapshot;
pub mod state;
pub mod util;
pub mod web;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use config::ServerConfig;
use state::AppState;

pub const DEFAULT_PORT: u16 = 8787;

#[derive(Debug, Clone, Default)]
pub struct ServeOptions {
    pub port: Option<u16>,
    pub data_dir: Option<PathBuf>,
    pub web_root: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
}

pub struct RunningServer {
    pub port: u16,
    pub admin_token: String,
    pub state: Arc<AppState>,
    pub addr: SocketAddr,
    handle: tokio::task::JoinHandle<()>,
}

impl RunningServer {
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub async fn shutdown(self) {
        self.handle.abort();
    }
}

pub async fn start(options: ServeOptions) -> Result<RunningServer, String> {
    let data_dir = options.data_dir.unwrap_or_else(config::app_data_dir);
    std::fs::create_dir_all(&data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
    let config = ServerConfig::load(&data_dir);

    let preferred = options.port.or(config.port).unwrap_or(DEFAULT_PORT);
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
    let listener = listener.ok_or_else(|| {
        format!(
            "无法监听端口 {preferred} 到 {}，请关闭占用这些端口的程序后重试。",
            preferred + 19
        )
    })?;

    let web_root = options.web_root.or_else(web::default_web_root);
    let state = AppState::new(data_dir.clone(), config.clone(), port, web_root);
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.port = Some(port);
        cfg.save(&data_dir);
    }

    if let Some(workspace) = options
        .workspace
        .or_else(|| config.workspace.as_ref().map(PathBuf::from))
    {
        if workspace.is_dir() {
            if let Err(err) = state.open_workspace(&workspace) {
                tracing::warn!("无法打开上次的工作区 {}：{err}", workspace.display());
            } else {
                state
                    .with_db(|db| db.interrupt_deliveries())
                    .map_err(|err| format!("无法恢复中断的交付记录：{err}"))?;
            }
        }
    }

    let router = api::build_router(state.clone());
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let handle = tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            tracing::error!("服务端停止：{err}");
        }
    });

    Ok(RunningServer {
        port,
        admin_token: config.admin_token,
        state,
        addr,
        handle,
    })
}
