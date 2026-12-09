use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use rust_embed::RustEmbed;

use crate::state::AppState;

#[derive(RustEmbed)]
#[folder = "../../web/dist/"]
struct EmbeddedDist;

pub async fn handle(State(state): State<Arc<AppState>>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/').to_string();
    if path.is_empty() {
        return Redirect::to("/creator").into_response();
    }

    let (app, rest) = if path == "review" || path.starts_with("review/") {
        (
            "review",
            path.trim_start_matches("review").trim_start_matches('/'),
        )
    } else if path == "creator" || path.starts_with("creator/") {
        (
            "creator",
            path.trim_start_matches("creator").trim_start_matches('/'),
        )
    } else {
        return not_found();
    };

    let candidate = if rest.is_empty() {
        format!("{app}/index.html")
    } else {
        format!("{app}/{rest}")
    };

    if let Some((bytes, mime)) = resolve(&state, &candidate) {
        return asset_response(bytes, &mime);
    }
    // 单页应用的前端路由回退到 index.html
    if !rest.contains('.') {
        if let Some((bytes, mime)) = resolve(&state, &format!("{app}/index.html")) {
            return asset_response(bytes, &mime);
        }
    }
    not_found()
}

fn resolve(state: &AppState, path: &str) -> Option<(Vec<u8>, String)> {
    if path.contains("..") {
        return None;
    }
    if let Some(root) = &state.web_root {
        let file = root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Ok(bytes) = std::fs::read(&file) {
            return Some((bytes, mime_for(path)));
        }
        return None;
    }
    EmbeddedDist::get(path).map(|file| (file.data.to_vec(), mime_for(path)))
}

fn mime_for(path: &str) -> String {
    let guess = mime_guess::from_path(path)
        .first_raw()
        .unwrap_or("application/octet-stream");
    if guess.starts_with("text/")
        || guess == "application/javascript"
        || guess == "application/json"
    {
        format!("{guess}; charset=utf-8")
    } else {
        guess.to_string()
    }
}

fn asset_response(bytes: Vec<u8>, mime: &str) -> Response {
    let mut response = Response::new(axum::body::Body::from(bytes));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "页面不存在").into_response()
}

pub fn default_web_root() -> Option<PathBuf> {
    std::env::var("GLX_REVIEW_WEB_ROOT")
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}
