use std::path::PathBuf;

use glx_review_server::{start, ServeOptions};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let mut options = ServeOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                options.port = args.next().and_then(|v| v.parse().ok());
            }
            "--data-dir" => {
                options.data_dir = args.next().map(PathBuf::from);
            }
            "--web-root" => {
                options.web_root = args.next().map(PathBuf::from);
            }
            "--workspace" => {
                options.workspace = args.next().map(PathBuf::from);
            }
            "--help" | "-h" => {
                println!(
                    "用法：review-server [--port 端口] [--data-dir 数据目录] [--web-root 前端目录] [--workspace 工作区]"
                );
                return;
            }
            other => {
                eprintln!("未知参数：{other}");
                std::process::exit(2);
            }
        }
    }

    match start(options).await {
        Ok(server) => {
            println!("局域网提审服务已启动");
            println!("  创作者页面： http://127.0.0.1:{}/creator", server.port);
            for url in server.state.lan_urls() {
                println!("  局域网地址： {url}");
                println!("  审核页面：   {url}/review");
            }
            println!("  创作者凭证： {}", server.admin_token);
            println!("按 Ctrl+C 结束服务。");
            let _ = tokio::signal::ctrl_c().await;
            println!("正在关闭服务…");
            server.shutdown().await;
        }
        Err(err) => {
            eprintln!("启动失败：{err}");
            std::process::exit(1);
        }
    }
}
