use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::Router;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::auth;
use crate::error::ApiError;
use crate::state::AppState;

mod admin;
mod events;
mod files;
mod review;

async fn admin_guard(State(state): State<Arc<AppState>>, request: Request, next: Next) -> Response {
    let token = auth::extract_token(request.headers(), query_token(request.uri()).as_deref());
    match token {
        Some(token) if token == state.admin_token => next.run(request).await,
        _ => {
            ApiError::Unauthorized("需要创作者凭证才能访问。请从创作者程序中打开这个页面。".into())
                .into_response()
        }
    }
}

fn query_token(uri: &axum::http::Uri) -> Option<String> {
    let query = uri.query()?;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        if key == "token" {
            return Some(value.replace('+', " "));
        }
    }
    None
}

/// 桌面端窗口（tauri://localhost）与本机浏览器需要跨域访问本机接口；
/// 只放行本机来源，局域网中的其他设备仍然必须持有令牌。
pub fn local_cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            origin.to_str().map(is_local_origin).unwrap_or(false)
        }))
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers(Any)
}

fn is_local_origin(origin: &str) -> bool {
    origin.starts_with("http://tauri.localhost")
        || origin.starts_with("tauri://localhost")
        || origin.starts_with("http://127.0.0.1:")
        || origin.starts_with("http://localhost:")
        || origin.starts_with("http://[::1]:")
}

async fn health() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "ok": true, "service": "glx-review-server" }))
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let admin_routes = Router::new()
        .route("/api/admin/status", get(admin::status))
        .route("/api/admin/workspace", post(admin::set_workspace))
        .route("/api/fs/roots", get(admin::fs_roots))
        .route("/api/fs/list", get(admin::fs_list))
        .route(
            "/api/projects",
            get(admin::list_projects).post(admin::create_project),
        )
        .route("/api/projects/preview", post(admin::preview_project))
        .route("/api/projects/adopt", post(admin::adopt_project))
        .route("/api/projects/{id}", get(admin::get_project))
        .route(
            "/api/projects/{id}/versions",
            get(admin::list_versions).post(admin::create_version),
        )
        .route(
            "/api/projects/{id}/versions/preview",
            post(admin::preview_version),
        )
        .route("/api/versions/{id}", get(admin::get_version))
        .route("/api/files/{id}/comments", post(admin::add_creator_comment))
        .route("/api/devices", get(admin::list_devices))
        .route("/api/devices/pairing-code", post(admin::reset_pairing_code))
        .route("/api/devices/discover", get(admin::discover_receivers))
        .route(
            "/api/devices/receivers/connect",
            post(admin::connect_receiver),
        )
        .route("/api/devices/{id}", patch(admin::update_device))
        .route("/api/devices/{id}/authorize", post(admin::authorize_device))
        .route("/api/devices/{id}/revoke", post(admin::revoke_device))
        .route("/api/devices/{id}/ping", post(admin::ping_receiver))
        .route(
            "/api/deliveries",
            get(admin::list_deliveries).post(admin::create_delivery),
        )
        .route("/api/deliveries/{id}", get(admin::get_delivery))
        .route("/api/deliveries/{id}/retry", post(admin::retry_delivery))
        .route("/api/events", get(events::admin_events))
        .route_layer(middleware::from_fn_with_state(state.clone(), admin_guard));

    Router::new()
        .route("/api/health", get(health))
        .route("/api/files/{id}/content", get(files::serve_file))
        .route("/api/review/join", post(review::join))
        .route("/api/review/session", get(review::session))
        .route("/api/review/tasks", get(review::tasks))
        .route("/api/review/versions/{id}", get(review::version_detail))
        .route(
            "/api/review/versions/{id}/decision",
            post(review::set_version_decision),
        )
        .route("/api/review/files/{id}/comments", post(review::add_comment))
        .route(
            "/api/review/files/{id}/decision",
            post(review::set_file_decision),
        )
        .route("/api/review/events", get(events::device_events))
        .merge(admin_routes)
        .fallback(crate::web::handle)
        .layer(local_cors())
        .with_state(state)
}
