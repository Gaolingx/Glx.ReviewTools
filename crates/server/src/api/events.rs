use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_core::Stream;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::auth;
use crate::error::ApiResult;
use crate::state::{AppState, ServerEvent};

#[derive(Debug, serde::Deserialize, Default)]
pub struct TokenQuery {
    pub token: Option<String>,
}

struct StreamGuard {
    state: Arc<AppState>,
    key: String,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.state.stream_closed(&self.key);
    }
}

fn event_stream(
    state: Arc<AppState>,
    key: String,
    device_id: Option<String>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    state.stream_opened(&key);
    let guard = StreamGuard {
        state: state.clone(),
        key: key.clone(),
    };
    let receiver = state.events.subscribe();
    let hello = tokio_stream::once(Ok(Event::default()
        .event("hello")
        .data(format!("{{\"key\":\"{key}\"}}"))));
    let updates = BroadcastStream::new(receiver).filter_map(move |message| {
        let _keep_guard_alive = &guard;
        let event = message.ok()?;
        if let Some(device) = &device_id {
            match &event.devices {
                Some(devices) if devices.iter().any(|d| d == device) => {}
                _ => return None,
            }
        }
        serde_json::to_string(&event)
            .ok()
            .map(|data| Ok(Event::default().event("update").data(data)))
    });
    hello.chain(updates)
}

pub async fn admin_events(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    auth::require_admin(&state, &headers, query.token.as_deref())?;
    Ok(Sse::new(event_stream(state, "admin".into(), None))
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15))))
}

pub async fn device_events(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let device = auth::identify_device(&state, &headers, query.token.as_deref())?;
    let _ = state.with_db(|db| db.touch_device(&device.id));
    Ok(Sse::new(event_stream(
        state,
        device.id.clone(),
        Some(device.id),
    ))
    .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15))))
}

#[allow(dead_code)]
fn _assert_event_serializable(event: &ServerEvent) -> String {
    serde_json::to_string(event).unwrap_or_default()
}
