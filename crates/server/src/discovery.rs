use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::UdpSocket;

use crate::models::DiscoveredReceiver;

pub const DISCOVERY_PORT: u16 = 8789;
pub const DISCOVERY_PROBE: &str = "glx-review-discover";

/// 在局域网内广播查找接收端（笔记本）。找不到时界面会提供手动输入地址的入口。
pub async fn scan_receivers(timeout: Duration) -> Vec<DiscoveredReceiver> {
    let socket = match UdpSocket::bind("0.0.0.0:0").await {
        Ok(socket) => socket,
        Err(_) => return Vec::new(),
    };
    let _ = socket.set_broadcast(true);

    let targets: Vec<SocketAddr> = vec![
        format!("255.255.255.255:{DISCOVERY_PORT}").parse().unwrap(),
        format!("127.0.0.1:{DISCOVERY_PORT}").parse().unwrap(),
    ];
    for target in targets {
        let _ = socket.send_to(DISCOVERY_PROBE.as_bytes(), target).await;
    }

    let deadline = tokio::time::Instant::now() + timeout;
    let mut found: Vec<DiscoveredReceiver> = Vec::new();
    let mut buffer = vec![0u8; 2048];
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline - now;
        let recv = tokio::time::timeout(remaining, socket.recv_from(&mut buffer)).await;
        let (len, addr) = match recv {
            Ok(Ok(value)) => value,
            _ => break,
        };
        let Ok(reply) = serde_json::from_slice::<serde_json::Value>(&buffer[..len]) else {
            continue;
        };
        if reply.get("service").and_then(|v| v.as_str()) != Some("glx-review-receiver") {
            continue;
        }
        let receiver = DiscoveredReceiver {
            device_id: reply
                .get("device_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            name: reply
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("接收电脑")
                .to_string(),
            host: addr.ip().to_string(),
            port: reply
                .get("http_port")
                .and_then(|v| v.as_u64())
                .unwrap_or(8788) as u16,
            app_version: reply
                .get("app_version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        };
        if !found
            .iter()
            .any(|r| r.device_id == receiver.device_id && r.host == receiver.host)
        {
            found.push(receiver);
        }
    }
    found
}
