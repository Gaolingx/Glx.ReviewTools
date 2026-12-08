//! 独立运行的接收端服务（无界面），用于自动化测试与无显示器的接收设备。
//!
//! 用法：receiver-service [--port 8788] [--data-dir 目录] [--receive-root 目录] [--auto-approve]

use std::path::PathBuf;

use glx_review_receiver_core::{start, ReceiverOptions};

#[tokio::main]
async fn main() {
    let mut options = ReceiverOptions {
        discovery: true,
        ..Default::default()
    };
    let mut auto_approve = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => options.port = args.next().and_then(|v| v.parse().ok()),
            "--data-dir" => options.data_dir = args.next().map(PathBuf::from),
            "--receive-root" => options.receive_root = args.next().map(PathBuf::from),
            "--auto-approve" => auto_approve = true,
            "--help" | "-h" => {
                println!("用法：receiver-service [--port 端口] [--data-dir 目录] [--receive-root 目录] [--auto-approve]");
                return;
            }
            other => {
                eprintln!("未知参数：{other}");
                std::process::exit(2);
            }
        }
    }

    match start(options).await {
        Ok(service) => {
            println!("接收端服务已启动：{}", service.base_url());
            println!("本机管理凭证：{}", service.admin_token);
            if auto_approve {
                let state = service.state.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        let pending: Vec<String> = state
                            .pair_requests
                            .lock()
                            .unwrap()
                            .values()
                            .filter(|request| request.status == "pending")
                            .map(|request| request.request_id.clone())
                            .collect();
                        for request_id in pending {
                            let token = glx_review_receiver_core::state::random_token(40);
                            let (server_id, creator_name) = {
                                let mut requests = state.pair_requests.lock().unwrap();
                                let Some(request) = requests.get_mut(&request_id) else {
                                    continue;
                                };
                                request.status = "approved".into();
                                request.token = Some(token.clone());
                                (request.server_id.clone(), request.creator_name.clone())
                            };
                            {
                                let mut creators = state.creators.lock().unwrap();
                                creators.retain(|c| c.server_id != server_id);
                                creators.push(glx_review_receiver_core::state::PairedCreator {
                                    server_id,
                                    creator_name,
                                    token_hash: glx_review_receiver_core::state::sha256_hex(
                                        token.as_bytes(),
                                    ),
                                    paired_at: glx_review_receiver_core::state::now_iso(),
                                });
                            }
                            state.persist_creators();
                            state.emit(
                                "pair.resolved",
                                serde_json::json!({ "request_id": request_id, "status": "approved" }),
                            );
                            println!("已自动批准配对请求 {request_id}");
                        }
                    }
                });
            }
            let _ = tokio::signal::ctrl_c().await;
            service.shutdown().await;
        }
        Err(err) => {
            eprintln!("启动失败：{err}");
            std::process::exit(1);
        }
    }
}
