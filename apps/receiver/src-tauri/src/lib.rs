use std::sync::Arc;

#[cfg(desktop)]
use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
#[cfg(desktop)]
use tauri_plugin_dialog::{DialogExt, FilePath};
#[cfg(desktop)]
use tauri_plugin_opener::OpenerExt;

pub struct ServiceInfo {
    base_url: String,
    token: String,
}

/// 保持接收服务在程序生命周期内运行。
pub struct ServiceHandle(pub Arc<glx_review_receiver_core::RunningReceiver>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfoPayload {
    base_url: String,
    token: String,
}

#[tauri::command]
fn get_server_info(state: State<'_, ServiceInfo>) -> ServiceInfoPayload {
    ServiceInfoPayload {
        base_url: state.base_url.clone(),
        token: state.token.clone(),
    }
}

#[cfg(desktop)]
fn to_path(file: FilePath) -> Option<PathBuf> {
    match file {
        FilePath::Path(path) => Some(path),
        FilePath::Url(url) => url.to_file_path().ok(),
    }
}

#[cfg(desktop)]
#[tauri::command]
async fn pick_folder(app: AppHandle, title: String) -> Result<Option<String>, String> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(&title)
        .pick_folder(move |path| {
            let _ = sender.send(path.and_then(to_path));
        });
    let path = receiver.await.map_err(|err| err.to_string())?;
    Ok(path.map(|p| p.to_string_lossy().to_string()))
}

/// 移动端没有文件夹选择器，返回空让界面按“未选择”处理。
#[cfg(mobile)]
#[tauri::command]
async fn pick_folder(_app: AppHandle, _title: String) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(desktop)]
#[tauri::command]
fn open_path(app: AppHandle, path: String) -> Result<(), String> {
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|err| err.to_string())
}

#[cfg(mobile)]
#[tauri::command]
fn open_path(_app: AppHandle, _path: String) -> Result<(), String> {
    Err("移动端不支持打开本地文件夹".to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let service = tauri::async_runtime::block_on(glx_review_receiver_core::start(
                glx_review_receiver_core::ReceiverOptions {
                    discovery: true,
                    ..Default::default()
                },
            ))?;
            app.manage(ServiceInfo {
                base_url: service.base_url(),
                token: service.admin_token.clone(),
            });
            app.manage(ServiceHandle(Arc::new(service)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_server_info,
            pick_folder,
            open_path
        ])
        .run(tauri::generate_context!())
        .expect("无法启动接收端程序");
}
