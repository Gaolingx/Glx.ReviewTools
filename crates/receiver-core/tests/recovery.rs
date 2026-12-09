use std::path::{Path, PathBuf};
use std::time::Duration;

use glx_review_receiver_core::{ReceiverOptions, RunningReceiver};
use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const REL_PATH: &str = "素材/恢复.bin";

struct TestReceiver {
    directory: PathBuf,
    receiver: Option<RunningReceiver>,
    client: Client,
    token: String,
}

impl TestReceiver {
    async fn new() -> Self {
        let directory =
            std::env::temp_dir().join(format!("glx-receiver-recovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(directory.join("root")).unwrap();
        // Reserve an ephemeral candidate without relying on a shared fixed test port.
        let port = loop {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            if port <= u16::MAX - 20 {
                break port;
            }
        };
        let receiver = glx_review_receiver_core::start(ReceiverOptions {
            data_dir: Some(directory.join("data")),
            receive_root: Some(directory.join("root")),
            port: Some(port),
            discovery: false,
            ..Default::default()
        })
        .await
        .unwrap();
        let mut ctx = Self {
            directory,
            receiver: Some(receiver),
            client: Client::builder()
                .no_proxy()
                // Every request must reach the listener of the current service,
                // rather than a pooled connection from before a restart.
                .pool_max_idle_per_host(0)
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap(),
            token: String::new(),
        };
        let request_id = uuid::Uuid::new_v4().to_string();
        response_json(
            ctx.client
                .post(format!("{}/v1/pair/request", ctx.base()))
                .json(&json!({
                    "request_id": request_id,
                    "creator_name": "恢复测试创作者",
                    "server_id": "recovery-test-server",
                })),
            200,
        )
        .await;
        response_json(
            ctx.client
                .post(format!(
                    "{}/local/pair-requests/{request_id}/approve",
                    ctx.base()
                ))
                .bearer_auth(&ctx.running().admin_token),
            200,
        )
        .await;
        let paired = response_json(
            ctx.client.get(format!(
                "{}/v1/pair/status?request_id={request_id}",
                ctx.base()
            )),
            200,
        )
        .await;
        assert_eq!(paired["status"], "approved");
        ctx.token = paired["token"].as_str().unwrap().to_string();
        ctx
    }

    fn running(&self) -> &RunningReceiver {
        self.receiver.as_ref().unwrap()
    }

    fn base(&self) -> String {
        self.running().base_url()
    }

    fn upload(&self, id: &str, range: &str, content: &[u8]) -> RequestBuilder {
        self.client
            .put(format!("{}/v1/deliveries/{id}/files/file-1", self.base()))
            .bearer_auth(&self.token)
            .header("Content-Range", range)
            .body(content.to_vec())
    }

    fn commit(&self, id: &str) -> RequestBuilder {
        self.client
            .post(format!("{}/v1/deliveries/{id}/commit", self.base()))
            .bearer_auth(&self.token)
    }

    async fn status(&self, id: &str) -> Value {
        response_json(
            self.client
                .get(format!("{}/v1/deliveries/{id}", self.base()))
                .bearer_auth(&self.token),
            200,
        )
        .await
    }

    async fn snapshot(&self) -> Value {
        response_json(
            self.client
                .get(format!("{}/local/status", self.base()))
                .bearer_auth(&self.running().admin_token),
            200,
        )
        .await
    }

    async fn begin(&self, id: &str, content: &[u8]) -> Value {
        response_json(
            self.client
                .post(format!("{}/v1/deliveries", self.base()))
                .bearer_auth(&self.token)
                .json(&manifest(id, content.len() as u64, &sha256(content))),
            200,
        )
        .await
    }

    async fn assert_uncommitted(&self, id: &str, target: &Path) {
        assert!(!target.join("交付清单.json").exists());
        let snapshot = self.snapshot().await;
        let delivery = snapshot["deliveries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|delivery| delivery["id"] == id)
            .unwrap();
        assert_ne!(delivery["status"], "completed");
        assert!(delivery["finished_at"].is_null());
        let persisted: Value = serde_json::from_slice(
            &std::fs::read(self.directory.join("data/deliveries.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(persisted[0], *delivery);
    }

    async fn assert_committed(&self, id: &str, target: &Path, content: &[u8]) {
        let delivered = std::fs::read(target.join(REL_PATH)).unwrap();
        assert_eq!(delivered, content);
        assert_eq!(sha256(&delivered), sha256(content));
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(target.join("交付清单.json")).unwrap()).unwrap();
        assert_eq!(manifest["files"][0]["sha256"], sha256(content));
        assert_eq!(manifest["files"][0]["size"], content.len());
        assert_eq!(manifest["files"][0]["rel_path"], REL_PATH);
        let snapshot = self.snapshot().await;
        assert_eq!(snapshot["deliveries"].as_array().unwrap().len(), 1);
        assert_eq!(snapshot["deliveries"][0]["id"], id);
        assert_eq!(snapshot["deliveries"][0]["status"], "completed");
        assert!(snapshot["deliveries"][0]["finished_at"].is_string());
        assert!(snapshot["deliveries"][0]["error"].is_null());
    }

    async fn restart(&mut self) {
        let receiver = self.receiver.take().unwrap();
        let port = receiver.port;
        let admin_token = receiver.admin_token.clone();
        receiver.shutdown().await;
        let receiver = glx_review_receiver_core::start(ReceiverOptions {
            data_dir: Some(self.directory.join("data")),
            receive_root: Some(self.directory.join("root")),
            port: Some(port),
            discovery: false,
            ..Default::default()
        })
        .await
        .unwrap();
        assert_eq!(receiver.port, port, "shutdown 必须在返回前释放原端口");
        assert_eq!(receiver.admin_token, admin_token);
        self.receiver = Some(receiver);
    }

    async fn shutdown(mut self) {
        self.receiver.take().unwrap().shutdown().await;
    }
}

impl Drop for TestReceiver {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

async fn response_json(request: RequestBuilder, expected_status: u16) -> Value {
    let response = request.send().await.expect("HTTP 请求失败");
    let status = response.status();
    let text = response.text().await.unwrap();
    assert_eq!(status.as_u16(), expected_status, "HTTP 响应：{text}");
    serde_json::from_str(&text).expect("响应应为 JSON")
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn content() -> Vec<u8> {
    (0..64 * 1024).map(|index| (index % 251) as u8).collect()
}

fn manifest(id: &str, size: u64, sha: &str) -> Value {
    json!({
        "delivery_id": id,
        "project_name": "异常恢复项目",
        "version_label": "V01",
        "total_bytes": size,
        "files": [{
            "file_id": "file-1",
            "rel_path": REL_PATH,
            "size": size,
            "sha256": sha,
        }],
    })
}

#[tokio::test]
async fn interrupted_http_body_keeps_acknowledged_offset_and_resumes() {
    let ctx = TestReceiver::new().await;
    let content = content();
    let half = content.len() / 2;
    let begun = ctx.begin("interrupted", &content).await;
    let target = PathBuf::from(begun["target_path"].as_str().unwrap());
    response_json(
        ctx.upload(
            "interrupted",
            &format!("bytes 0-{}/{}", half - 1, content.len()),
            &content[..half],
        ),
        200,
    )
    .await;

    // Close the next request midway through its body, after an acknowledged chunk.
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", ctx.running().port))
        .await
        .unwrap();
    let headers = format!(
        "PUT /v1/deliveries/interrupted/files/file-1 HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        ctx.token, half, content.len() - 1, content.len(), content.len() - half,
    );
    stream.write_all(headers.as_bytes()).await.unwrap();
    stream.write_all(&content[half..half + 1024]).await.unwrap();
    stream.shutdown().await.unwrap();
    let mut reply = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut reply))
        .await
        .expect("中断的 HTTP 请求应及时结束")
        .unwrap();
    drop(stream);
    let status = ctx.status("interrupted").await;
    assert_eq!(status["received_bytes"], half);
    assert_eq!(status["files"][0]["received_bytes"], half);
    assert_eq!(
        std::fs::read(target.join(REL_PATH)).unwrap(),
        content[..half]
    );
    let wrong_offset = response_json(
        ctx.upload(
            "interrupted",
            &format!("bytes 0-0/{}", content.len()),
            &content[..1],
        ),
        409,
    )
    .await;
    assert_eq!(wrong_offset["error"]["code"], "offset_mismatch");
    let incomplete = response_json(ctx.commit("interrupted"), 409).await;
    assert_eq!(incomplete["error"]["code"], "incomplete");
    ctx.assert_uncommitted("interrupted", &target).await;
    response_json(
        ctx.upload(
            "interrupted",
            &format!("bytes {}-{}/{}", half, content.len() - 1, content.len()),
            &content[half..],
        ),
        200,
    )
    .await;
    ctx.assert_uncommitted("interrupted", &target).await;
    response_json(ctx.commit("interrupted"), 200).await;
    ctx.assert_committed("interrupted", &target, &content).await;
    ctx.shutdown().await;
}

#[tokio::test]
async fn restart_on_same_port_preserves_pairing_and_partial_delivery() {
    let mut ctx = TestReceiver::new().await;
    let content = content();
    let half = content.len() / 2;
    let begun = ctx.begin("restart", &content).await;
    let target = PathBuf::from(begun["target_path"].as_str().unwrap());
    response_json(
        ctx.upload(
            "restart",
            &format!("bytes 0-{}/{}", half - 1, content.len()),
            &content[..half],
        ),
        200,
    )
    .await;
    ctx.assert_uncommitted("restart", &target).await;
    ctx.restart().await;
    // Both requests use the creator token issued before shutdown.
    response_json(
        ctx.client
            .post(format!("{}/v1/ping", ctx.base()))
            .bearer_auth(&ctx.token),
        200,
    )
    .await;
    let status = ctx.status("restart").await;
    assert_eq!(status["received_bytes"], half);
    assert_eq!(status["files"][0]["received_bytes"], half);
    assert_eq!(status["files"][0]["status"], "transferring");
    assert_eq!(status["target_path"], begun["target_path"]);
    assert_eq!(
        std::fs::read(target.join(REL_PATH)).unwrap(),
        content[..half]
    );
    assert_eq!(ctx.begin("restart", &content).await, status);
    let incomplete = response_json(ctx.commit("restart"), 409).await;
    assert_eq!(incomplete["error"]["code"], "incomplete");
    ctx.assert_uncommitted("restart", &target).await;
    response_json(
        ctx.upload(
            "restart",
            &format!("bytes {}-{}/{}", half, content.len() - 1, content.len()),
            &content[half..],
        ),
        200,
    )
    .await;
    response_json(ctx.commit("restart"), 200).await;
    ctx.assert_committed("restart", &target, &content).await;
    ctx.restart().await;
    assert_eq!(ctx.status("restart").await["status"], "completed");
    ctx.assert_committed("restart", &target, &content).await;
    ctx.shutdown().await;
}

#[tokio::test]
async fn insufficient_space_rejects_manifest_without_records_or_files() {
    let ctx = TestReceiver::new().await;
    let root = ctx.directory.join("root");
    let free = fs2::available_space(&root).unwrap();
    // Only declare the size. Never allocate or upload a body of this size.
    let oversized = free.checked_add(1024 * 1024 * 1024).unwrap();
    for (id, size) in [("disk-full", oversized), ("size-overflow", u64::MAX)] {
        let error = response_json(
            ctx.client
                .post(format!("{}/v1/deliveries", ctx.base()))
                .bearer_auth(&ctx.token)
                .json(&manifest(id, size, &sha256(b"unused"))),
            507,
        )
        .await;
        assert_eq!(error["error"]["code"], "insufficient_storage");
        let message = error["error"]["message"].as_str().unwrap();
        assert!(message.contains("磁盘空间不足"), "{message}");
        assert!(
            message.contains("需要") && message.contains("可用"),
            "{message}"
        );
        assert!(
            message.contains("清理空间") && message.contains("重试"),
            "{message}"
        );
        response_json(
            ctx.client
                .get(format!("{}/v1/deliveries/{id}", ctx.base()))
                .bearer_auth(&ctx.token),
            404,
        )
        .await;
        response_json(ctx.commit(id), 404).await;
        assert!(ctx.snapshot().await["deliveries"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        assert!(!ctx.directory.join("data/deliveries.json").exists());
    }
    ctx.shutdown().await;
}

#[tokio::test]
async fn checksum_mismatch_resets_progress_and_retry_recovers() {
    let ctx = TestReceiver::new().await;
    let content = content();
    let half = content.len() / 2;
    let begun = ctx.begin("checksum", &content).await;
    let target = PathBuf::from(begun["target_path"].as_str().unwrap());
    response_json(
        ctx.upload(
            "checksum",
            &format!("bytes 0-{}/{}", half - 1, content.len()),
            &content[..half],
        ),
        200,
    )
    .await;
    let mut corrupted = content[half..].to_vec();
    corrupted[0] ^= 0xff;
    let error = response_json(
        ctx.upload(
            "checksum",
            &format!("bytes {}-{}/{}", half, content.len() - 1, content.len()),
            &corrupted,
        ),
        409,
    )
    .await;
    assert_eq!(error["error"]["code"], "checksum_mismatch");
    assert!(!target.join(REL_PATH).exists());
    let status = ctx.status("checksum").await;
    assert_eq!(status["status"], "failed");
    assert_eq!(status["received_bytes"], 0);
    assert_eq!(status["files"][0]["received_bytes"], 0);
    assert_eq!(status["files"][0]["status"], "failed");
    ctx.assert_uncommitted("checksum", &target).await;
    let incomplete = response_json(ctx.commit("checksum"), 409).await;
    assert_eq!(incomplete["error"]["code"], "incomplete");
    assert_eq!(ctx.begin("checksum", &content).await, status);
    let retry = response_json(
        ctx.upload(
            "checksum",
            &format!("bytes 0-{}/{}", half - 1, content.len()),
            &content[..half],
        ),
        200,
    )
    .await;
    assert_eq!(retry["status"], "receiving");
    assert_eq!(retry["received_bytes"], half);
    assert!(ctx.snapshot().await["deliveries"][0]["error"].is_null());
    ctx.assert_uncommitted("checksum", &target).await;
    response_json(
        ctx.upload(
            "checksum",
            &format!("bytes {}-{}/{}", half, content.len() - 1, content.len()),
            &content[half..],
        ),
        200,
    )
    .await;
    response_json(ctx.commit("checksum"), 200).await;
    ctx.assert_committed("checksum", &target, &content).await;
    ctx.shutdown().await;
}

#[tokio::test]
async fn malformed_content_ranges_return_errors_without_panicking_or_advancing() {
    let ctx = TestReceiver::new().await;
    let content = b"range-test";
    let begun = ctx.begin("ranges", content).await;
    let target = PathBuf::from(begun["target_path"].as_str().unwrap());
    for range in [
        "nonsense",
        "bytes */10",
        "bytes 0-1/*",
        "bytes 0-x/10",
        "bytes 0-0/0",
        "bytes 0-10/10",
        "bytes 0-18446744073709551615/10",
        "bytes 18446744073709551616-1/10",
        "bytes 0-1/10", // The body is one byte, not two.
    ] {
        let error = response_json(ctx.upload("ranges", range, b"r"), 400).await;
        assert_eq!(error["error"]["code"], "bad_request", "{range}");
        assert_eq!(ctx.status("ranges").await["received_bytes"], 0);
        assert!(!target.join(REL_PATH).exists());
    }
    response_json(ctx.upload("ranges", "bytes 0-4/10", &content[..5]), 200).await;
    let before = std::fs::read(target.join(REL_PATH)).unwrap();
    // start matches the acknowledged offset, so reversed ranges must be validated
    // before the old end + 1 - start expression could underflow.
    let error = response_json(ctx.upload("ranges", "bytes 5-0/10", b"x"), 400).await;
    assert_eq!(error["error"]["code"], "bad_request");
    assert_eq!(ctx.status("ranges").await["received_bytes"], 5);
    assert_eq!(std::fs::read(target.join(REL_PATH)).unwrap(), before);
    ctx.assert_uncommitted("ranges", &target).await;
    response_json(ctx.upload("ranges", "bytes 5-9/10", &content[5..]), 200).await;
    response_json(ctx.commit("ranges"), 200).await;
    ctx.assert_committed("ranges", &target, content).await;
    ctx.shutdown().await;
}
