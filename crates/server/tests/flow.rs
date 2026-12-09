//! 端到端后端流程测试：创作者服务端 + 接收端在同一台机器上真实运行，
//! 通过 HTTP 完成“工作区 → 项目 → 提审 → 审核 → 交付”的完整链路。

use std::path::PathBuf;

use serde_json::{json, Value};

/// 接收端会占用固定的局域网发现端口，因此这些测试需要串行执行。
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glx-review-test-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Ctx {
    client: reqwest::Client,
    server: glx_review_server::RunningServer,
    receiver: glx_review_receiver_core::RunningReceiver,
    admin_token: String,
    receiver_token: String,
}

async fn call(
    ctx: &Ctx,
    method: reqwest::Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (reqwest::StatusCode, Value) {
    let url = format!("{}{}", ctx.server.base_url(), path);
    let mut request = ctx.client.request(method, url);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.expect("请求失败");
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text));
    (status, value)
}

async fn setup() -> Ctx {
    let data_dir = temp_dir("server-data");
    let receiver_data = temp_dir("receiver-data");
    let receive_root = temp_dir("receive-root");

    let server = glx_review_server::start(glx_review_server::ServeOptions {
        port: Some(18787),
        data_dir: Some(data_dir),
        web_root: None,
        workspace: None,
    })
    .await
    .expect("服务端启动失败");

    let receiver = glx_review_receiver_core::start(glx_review_receiver_core::ReceiverOptions {
        data_dir: Some(receiver_data),
        receive_root: Some(receive_root),
        port: Some(18788),
        name: Some("测试接收电脑".into()),
        discovery: true,
    })
    .await
    .expect("接收端启动失败");

    let admin_token = server.admin_token.clone();
    let receiver_token = receiver.admin_token.clone();
    Ctx {
        client: reqwest::Client::new(),
        server,
        receiver,
        admin_token,
        receiver_token,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn full_review_and_delivery_flow() {
    let _guard = SERIAL.lock().await;
    let ctx = setup().await;
    let admin = ctx.admin_token.clone();

    // 1. 选择工作区
    let workspace = temp_dir("workspace-main");
    let (status, body) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/admin/workspace",
        Some(&admin),
        Some(json!({ "path": workspace.to_string_lossy() })),
    )
    .await;
    assert_eq!(status, 200, "选择工作区失败：{body}");

    // 2. 创建项目（先预览保存位置）
    let (status, preview) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/projects/preview",
        Some(&admin),
        Some(json!({ "project_date": "2026-12-08", "brand": "星野", "name": "春季新品" })),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(preview["exists"], json!(false));
    let folder_path = preview["folder_path"].as_str().unwrap().to_string();
    assert!(folder_path.contains("2026-12-08_星野_春季新品"));

    let (status, project) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/projects",
        Some(&admin),
        Some(json!({ "project_date": "2026-12-08", "brand": "星野", "name": "春季新品" })),
    )
    .await;
    assert_eq!(status, 200, "创建项目失败：{project}");
    let project_id = project["id"].as_str().unwrap().to_string();
    assert!(PathBuf::from(&folder_path).is_dir());

    // 同名项目必须给出明确冲突，而不是静默覆盖
    let (status, conflict) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/projects",
        Some(&admin),
        Some(json!({ "project_date": "2026-12-08", "brand": "星野", "name": "春季新品" })),
    )
    .await;
    assert_eq!(status, 409, "同名项目应当返回冲突：{conflict}");
    assert!(conflict["error"]["detail"]["folder_path"].is_string());

    // 3. 准备待审文件
    let source = temp_dir("source");
    std::fs::write(source.join("文案.txt"), "这是一段待审核的文案。".as_bytes()).unwrap();
    std::fs::write(
        source.join("海报.png"),
        b"\x89PNG\r\n\x1a\nfake-image-bytes",
    )
    .unwrap();
    let video_path = source.join("宣传片.mp4");
    let video_bytes: Vec<u8> = (0..(300 * 1024)).map(|i| (i % 251) as u8).collect();
    std::fs::write(&video_path, &video_bytes).unwrap();
    let assets = source.join("素材");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join("细节图.jpg"), b"fake-jpeg").unwrap();

    // 4. 审核设备加入并被授权
    let (status, server_status) = call(
        &ctx,
        reqwest::Method::GET,
        "/api/admin/status",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let code = server_status["pairing"]["code"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, join) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/review/join",
        None,
        Some(json!({ "code": code, "device_name": "我的手机", "platform": "iOS" })),
    )
    .await;
    assert_eq!(status, 200, "加入失败：{join}");
    let device_token = join["token"].as_str().unwrap().to_string();
    let device_id = join["device_id"].as_str().unwrap().to_string();
    assert_eq!(join["status"], json!("pending"));

    // 未授权设备不能查看任务
    let (status, _) = call(
        &ctx,
        reqwest::Method::GET,
        "/api/review/tasks",
        Some(&device_token),
        None,
    )
    .await;
    assert_eq!(status, 403, "未授权设备不应看到任务");

    let (status, _) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/devices/{device_id}/authorize"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);

    // 5. 提交前预览文件清单
    let items = json!([
        { "path": source.join("文案.txt").to_string_lossy(), "is_dir": false },
        { "path": video_path.to_string_lossy(), "is_dir": false },
        { "path": assets.to_string_lossy(), "is_dir": true }
    ]);
    let (status, plan) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/projects/{project_id}/versions/preview"),
        Some(&admin),
        Some(json!({ "items": items, "note": "第一版", "reviewer_device_ids": [] })),
    )
    .await;
    assert_eq!(status, 200, "预览失败：{plan}");
    assert_eq!(plan["file_count"], json!(3));
    let kinds: Vec<String> = plan["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["kind"].as_str().unwrap().to_string())
        .collect();
    assert!(kinds.contains(&"text".to_string()));
    assert!(kinds.contains(&"video".to_string()));
    assert!(kinds.contains(&"image".to_string()));

    // 6. 提交 V01
    let (status, version) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/projects/{project_id}/versions"),
        Some(&admin),
        Some(json!({
            "items": items,
            "note": "第一版，请审核",
            "reviewer_device_ids": [device_id]
        })),
    )
    .await;
    assert_eq!(status, 200, "提交审核失败：{version}");
    assert_eq!(version["version"]["label"], json!("V01"));
    let version_id = version["version"]["id"].as_str().unwrap().to_string();
    let files = version["files"].as_array().unwrap().clone();
    let video_file_id = files.iter().find(|f| f["kind"] == json!("video")).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let text_file_id = files.iter().find(|f| f["kind"] == json!("text")).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 7. 提交后修改工作区文件，版本内容不能变化
    std::fs::write(source.join("文案.txt"), "被修改后的文案".as_bytes()).unwrap();

    // 8. 审核端可以真正取到文件内容，并支持分段请求（视频拖动）
    let response = ctx
        .client
        .get(format!(
            "{}/api/files/{text_file_id}/content",
            ctx.server.base_url()
        ))
        .bearer_auth(&device_token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let text = response.text().await.unwrap();
    assert_eq!(
        text, "这是一段待审核的文案。",
        "版本内容不应受工作区修改影响"
    );

    let response = ctx
        .client
        .get(format!(
            "{}/api/files/{video_file_id}/content",
            ctx.server.base_url()
        ))
        .bearer_auth(&device_token)
        .header("Range", "bytes=100-199")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 206);
    let partial = response.bytes().await.unwrap();
    assert_eq!(partial.len(), 100);
    assert_eq!(partial[0], 100);

    // 未携带凭证不能取到文件
    let response = ctx
        .client
        .get(format!(
            "{}/api/files/{video_file_id}/content",
            ctx.server.base_url()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 401);

    // 9. 评论（含时间码）与审核决定
    let (status, comment) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/review/files/{video_file_id}/comments"),
        Some(&device_token),
        Some(json!({ "body": "第 2 秒的画面需要调整", "timecode_ms": 2000 })),
    )
    .await;
    assert_eq!(status, 200, "评论失败：{comment}");
    assert_eq!(comment["timecode_ms"], json!(2000));

    let (status, detail) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/review/files/{video_file_id}/decision"),
        Some(&device_token),
        Some(json!({ "decision": "changes_requested" })),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(detail["version"]["status"], json!("changes_requested"));

    // 未通过的版本不能交付
    let (status, refused) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/deliveries",
        Some(&admin),
        Some(json!({ "version_id": version_id, "device_id": "unknown" })),
    )
    .await;
    assert_ne!(status, 200, "不应允许交付：{refused}");

    // 10. 重新提审 V02，旧版本与旧评论保留
    std::fs::write(source.join("文案.txt"), "修改后的第二版文案".as_bytes()).unwrap();
    let (status, v2) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/projects/{project_id}/versions"),
        Some(&admin),
        Some(json!({
            "items": [{ "path": source.join("文案.txt").to_string_lossy(), "is_dir": false }],
            "note": "第二版",
            "reviewer_device_ids": [device_id]
        })),
    )
    .await;
    assert_eq!(status, 200, "重新提审失败：{v2}");
    assert_eq!(v2["version"]["label"], json!("V02"));
    let v2_id = v2["version"]["id"].as_str().unwrap().to_string();
    let v2_file_id = v2["files"][0]["id"].as_str().unwrap().to_string();

    let (status, old) = call(
        &ctx,
        reqwest::Method::GET,
        &format!("/api/versions/{version_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(old["comments"].as_array().unwrap().len(), 1, "旧评论应保留");
    assert_eq!(
        old["siblings"].as_array().unwrap().len(),
        2,
        "历史版本应保留"
    );

    // 11. 审核通过（针对具体版本的具体文件）
    let (status, approved) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/review/versions/{v2_id}/decision"),
        Some(&device_token),
        Some(json!({ "decision": "approved" })),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(approved["version"]["status"], json!("approved"));

    // 12. 连接接收电脑（发现 → 请求 → 接收端批准）
    let (status, found) = call(
        &ctx,
        reqwest::Method::GET,
        "/api/devices/discover",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let receivers = found.as_array().unwrap();
    assert!(!receivers.is_empty(), "应当能发现接收端：{found}");
    let receiver_host = receivers[0]["host"].as_str().unwrap().to_string();
    let receiver_port = receivers[0]["port"].as_u64().unwrap();

    let receiver_admin = ctx.receiver_token.clone();
    let receiver_base = ctx.receiver.base_url();
    let client = ctx.client.clone();
    let approve_task = tokio::spawn(async move {
        for _ in 0..60 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let response = client
                .get(format!("{receiver_base}/local/status"))
                .bearer_auth(&receiver_admin)
                .send()
                .await
                .unwrap();
            let snapshot: Value = response.json().await.unwrap();
            if let Some(request) = snapshot["pair_requests"].as_array().and_then(|a| a.first()) {
                let id = request["request_id"].as_str().unwrap().to_string();
                let response = client
                    .post(format!("{receiver_base}/local/pair-requests/{id}/approve"))
                    .bearer_auth(&receiver_admin)
                    .send()
                    .await
                    .unwrap();
                assert!(response.status().is_success());
                return true;
            }
        }
        false
    });

    let (status, device) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/devices/receivers/connect",
        Some(&admin),
        Some(json!({ "host": receiver_host, "port": receiver_port })),
    )
    .await;
    assert_eq!(status, 200, "连接接收电脑失败：{device}");
    assert!(approve_task.await.unwrap(), "接收端应当批准配对");
    let receiver_device_id = device["id"].as_str().unwrap().to_string();

    // 13. 正式交付
    let (status, delivery) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/deliveries",
        Some(&admin),
        Some(json!({ "version_id": v2_id, "device_id": receiver_device_id })),
    )
    .await;
    assert_eq!(status, 200, "发起交付失败：{delivery}");
    let delivery_id = delivery["id"].as_str().unwrap().to_string();

    let mut final_delivery = delivery.clone();
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, current) = call(
            &ctx,
            reqwest::Method::GET,
            &format!("/api/deliveries/{delivery_id}"),
            Some(&admin),
            None,
        )
        .await;
        final_delivery = current.clone();
        if current["status"] == json!("completed") || current["status"] == json!("failed") {
            break;
        }
    }
    assert_eq!(
        final_delivery["status"],
        json!("completed"),
        "交付应当成功：{final_delivery}"
    );

    let target = final_delivery["target_path"].as_str().unwrap().to_string();
    let delivered_file = PathBuf::from(&target).join("文案.txt");
    let content = std::fs::read_to_string(&delivered_file).unwrap();
    assert_eq!(
        content, "修改后的第二版文案",
        "交付内容必须与被批准的版本一致"
    );
    assert!(PathBuf::from(&target).join("交付清单.json").is_file());

    // 14. 接收端记录同样保留
    let response = ctx
        .client
        .get(format!("{}/local/status", ctx.receiver.base_url()))
        .bearer_auth(&ctx.receiver_token)
        .send()
        .await
        .unwrap();
    let snapshot: Value = response.json().await.unwrap();
    assert_eq!(snapshot["deliveries"][0]["status"], json!("completed"));

    // 15. 取消授权后设备立即失去访问能力
    let (status, _) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/devices/{device_id}/revoke"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = call(
        &ctx,
        reqwest::Method::GET,
        "/api/review/tasks",
        Some(&device_token),
        None,
    )
    .await;
    assert_eq!(status, 403, "取消授权后不应再看到任务");

    let _ = v2_file_id;
    ctx.server.shutdown().await;
    ctx.receiver.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_keeps_all_records() {
    let _guard = SERIAL.lock().await;
    let data_dir = temp_dir("persist-server-data");
    let workspace = temp_dir("persist-workspace");

    let server = glx_review_server::start(glx_review_server::ServeOptions {
        port: Some(18887),
        data_dir: Some(data_dir.clone()),
        web_root: None,
        workspace: None,
    })
    .await
    .unwrap();
    let admin = server.admin_token.clone();
    let client = reqwest::Client::new();
    let base = server.base_url();

    let response = client
        .post(format!("{base}/api/admin/workspace"))
        .bearer_auth(&admin)
        .json(&json!({ "path": workspace.to_string_lossy() }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());

    let project: Value = client
        .post(format!("{base}/api/projects"))
        .bearer_auth(&admin)
        .json(&json!({ "project_date": "2026-12-08", "brand": "品牌", "name": "持久化项目" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let project_id = project["id"].as_str().unwrap().to_string();

    let source = temp_dir("persist-source");
    std::fs::write(source.join("a.txt"), b"hello").unwrap();
    let status: Value = client
        .get(format!("{base}/api/admin/status"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = status["pairing"]["code"].as_str().unwrap().to_string();
    let join: Value = client
        .post(format!("{base}/api/review/join"))
        .json(&json!({ "code": code, "device_name": "平板", "platform": "Android" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let device_id = join["device_id"].as_str().unwrap().to_string();
    client
        .post(format!("{base}/api/devices/{device_id}/authorize"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap();

    let version: Value = client
        .post(format!("{base}/api/projects/{project_id}/versions"))
        .bearer_auth(&admin)
        .json(&json!({
            "items": [{ "path": source.join("a.txt").to_string_lossy(), "is_dir": false }],
            "note": "持久化测试",
            "reviewer_device_ids": [device_id]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let version_id = version["version"]["id"].as_str().unwrap().to_string();

    server.shutdown().await;

    // 重启后数据仍然存在，并且记住工作区
    let server = glx_review_server::start(glx_review_server::ServeOptions {
        port: Some(18887),
        data_dir: Some(data_dir),
        web_root: None,
        workspace: None,
    })
    .await
    .unwrap();
    let base = server.base_url();
    let detail: Value = client
        .get(format!("{base}/api/versions/{version_id}"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(detail["version"]["label"], json!("V01"));
    assert_eq!(detail["files"].as_array().unwrap().len(), 1);

    let devices: Value = client
        .get(format!("{base}/api/devices"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(devices[0]["status"], json!("authorized"));

    let status: Value = client
        .get(format!("{base}/api/admin/status"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(status["workspace"]["path"].is_string(), "应当记住工作区");

    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unapproved_version_cannot_be_delivered_and_pairing_can_be_denied() {
    let _guard = SERIAL.lock().await;
    let ctx = setup().await;
    let admin = ctx.admin_token.clone();

    let workspace = temp_dir("guard-workspace");
    let (status, _) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/admin/workspace",
        Some(&admin),
        Some(json!({ "path": workspace.to_string_lossy() })),
    )
    .await;
    assert_eq!(status, 200);

    let (_, project) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/projects",
        Some(&admin),
        Some(json!({ "project_date": "2026-12-08", "brand": "品牌", "name": "守卫项目" })),
    )
    .await;
    let project_id = project["id"].as_str().unwrap().to_string();

    let (_, server_status) = call(
        &ctx,
        reqwest::Method::GET,
        "/api/admin/status",
        Some(&admin),
        None,
    )
    .await;
    let code = server_status["pairing"]["code"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, join) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/review/join",
        None,
        Some(json!({ "code": code, "device_name": "审核手机", "platform": "iOS" })),
    )
    .await;
    let device_id = join["device_id"].as_str().unwrap().to_string();
    call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/devices/{device_id}/authorize"),
        Some(&admin),
        None,
    )
    .await;

    let source = temp_dir("guard-source");
    std::fs::write(source.join("a.txt"), b"content").unwrap();
    let (_, version) = call(
        &ctx,
        reqwest::Method::POST,
        &format!("/api/projects/{project_id}/versions"),
        Some(&admin),
        Some(json!({
            "items": [{ "path": source.join("a.txt").to_string_lossy(), "is_dir": false }],
            "note": "未审核的版本",
            "reviewer_device_ids": [device_id]
        })),
    )
    .await;
    let version_id = version["version"]["id"].as_str().unwrap().to_string();
    assert_eq!(version["version"]["status"], json!("submitted"));

    // 接收端拒绝配对：创作者侧得到明确提示
    let (_, found) = call(
        &ctx,
        reqwest::Method::GET,
        "/api/devices/discover",
        Some(&admin),
        None,
    )
    .await;
    let host = found[0]["host"].as_str().unwrap().to_string();
    let port = found[0]["port"].as_u64().unwrap();

    let receiver_admin = ctx.receiver_token.clone();
    let receiver_base = ctx.receiver.base_url();
    let client = ctx.client.clone();
    let deny_task = tokio::spawn(async move {
        for _ in 0..60 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let snapshot: Value = client
                .get(format!("{receiver_base}/local/status"))
                .bearer_auth(&receiver_admin)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(request) = snapshot["pair_requests"].as_array().and_then(|a| a.first()) {
                let id = request["request_id"].as_str().unwrap().to_string();
                client
                    .post(format!("{receiver_base}/local/pair-requests/{id}/deny"))
                    .bearer_auth(&receiver_admin)
                    .send()
                    .await
                    .unwrap();
                return true;
            }
        }
        false
    });
    let (status, denied) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/devices/receivers/connect",
        Some(&admin),
        Some(json!({ "host": host, "port": port })),
    )
    .await;
    assert!(deny_task.await.unwrap());
    assert_eq!(status, 400, "被拒绝的配对应当失败：{denied}");
    assert!(denied["error"]["message"]
        .as_str()
        .unwrap()
        .contains("拒绝"));

    // 正常配对后，未审核通过的版本仍然不能交付
    let receiver_admin = ctx.receiver_token.clone();
    let receiver_base = ctx.receiver.base_url();
    let client = ctx.client.clone();
    let approve_task = tokio::spawn(async move {
        for _ in 0..60 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let snapshot: Value = client
                .get(format!("{receiver_base}/local/status"))
                .bearer_auth(&receiver_admin)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(request) = snapshot["pair_requests"].as_array().and_then(|a| a.first()) {
                let id = request["request_id"].as_str().unwrap().to_string();
                client
                    .post(format!("{receiver_base}/local/pair-requests/{id}/approve"))
                    .bearer_auth(&receiver_admin)
                    .send()
                    .await
                    .unwrap();
                return true;
            }
        }
        false
    });
    let (status, device) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/devices/receivers/connect",
        Some(&admin),
        Some(json!({ "host": host, "port": port })),
    )
    .await;
    assert_eq!(status, 200, "配对应当成功：{device}");
    assert!(approve_task.await.unwrap());
    let receiver_device_id = device["id"].as_str().unwrap().to_string();

    let (status, refused) = call(
        &ctx,
        reqwest::Method::POST,
        "/api/deliveries",
        Some(&admin),
        Some(json!({ "version_id": version_id, "device_id": receiver_device_id })),
    )
    .await;
    assert_eq!(status, 400, "未通过的版本不能交付：{refused}");
    assert!(refused["error"]["message"]
        .as_str()
        .unwrap()
        .contains("审核通过"));

    // 接收目录里不应出现任何文件
    let entries: Vec<_> = std::fs::read_dir(ctx.receiver.state.receive_root())
        .unwrap()
        .collect();
    assert!(entries.is_empty(), "提审阶段不应把文件送到接收电脑");

    ctx.server.shutdown().await;
    ctx.receiver.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn receiver_supports_resume_and_rejects_wrong_offsets() {
    let _guard = SERIAL.lock().await;
    let ctx = setup().await;
    let base = ctx.receiver.base_url();
    let client = ctx.client.clone();

    // 直接向接收端发起一次配对并批准，拿到配对令牌
    let request_id = uuid::Uuid::new_v4().to_string();
    let response = client
        .post(format!("{base}/v1/pair/request"))
        .json(&json!({
            "request_id": request_id,
            "creator_name": "测试创作者",
            "server_id": "test-server"
        }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());

    let response = client
        .post(format!("{base}/local/pair-requests/{request_id}/approve"))
        .bearer_auth(&ctx.receiver_token)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());

    let status: Value = client
        .get(format!("{base}/v1/pair/status?request_id={request_id}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = status["token"].as_str().unwrap().to_string();

    let content = vec![7u8; 10 * 1024];
    let sha = {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(&content);
        hex::encode(hasher.finalize())
    };

    let response = client
        .post(format!("{base}/v1/deliveries"))
        .bearer_auth(&token)
        .json(&json!({
            "delivery_id": "resume-test",
            "project_name": "续传项目",
            "version_label": "V01",
            "total_bytes": content.len(),
            "files": [{
                "file_id": "file-1",
                "rel_path": "目录/大文件.bin",
                "size": content.len(),
                "sha256": sha
            }]
        }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success(), "创建交付失败");

    // 先传前半段（模拟传输中断）
    let half = content.len() / 2;
    let response = client
        .put(format!("{base}/v1/deliveries/resume-test/files/file-1"))
        .bearer_auth(&token)
        .header(
            "Content-Range",
            format!("bytes 0-{}/{}", half - 1, content.len()),
        )
        .body(content[..half].to_vec())
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());

    // 接收端记录了已收到的字节数，续传从这里继续
    let state: Value = client
        .get(format!("{base}/v1/deliveries/resume-test"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(state["files"][0]["received_bytes"], json!(half as i64));

    // 位置不对的写入会被明确拒绝，而不是覆盖或假装成功
    let response = client
        .put(format!("{base}/v1/deliveries/resume-test/files/file-1"))
        .bearer_auth(&token)
        .header("Content-Range", format!("bytes 0-9/{}", content.len()))
        .body(content[..10].to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 409, "偏移不匹配应当被拒绝");

    // 未收完时不能提交
    let response = client
        .post(format!("{base}/v1/deliveries/resume-test/commit"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 409, "未收完不应允许提交");

    // 续传剩余部分并提交
    let response = client
        .put(format!("{base}/v1/deliveries/resume-test/files/file-1"))
        .bearer_auth(&token)
        .header(
            "Content-Range",
            format!("bytes {}-{}/{}", half, content.len() - 1, content.len()),
        )
        .body(content[half..].to_vec())
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());

    let response = client
        .post(format!("{base}/v1/deliveries/resume-test/commit"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success(), "提交应当成功");
    let body: Value = response.json().await.unwrap();
    let target = body["target_path"].as_str().unwrap().to_string();
    let delivered = std::fs::read(
        std::path::Path::new(&target)
            .join("目录")
            .join("大文件.bin"),
    )
    .unwrap();
    assert_eq!(delivered, content, "续传后的文件必须与原始内容一致");

    ctx.server.shutdown().await;
    ctx.receiver.shutdown().await;
}
